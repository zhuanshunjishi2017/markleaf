// AppWindow:GTK 壳——HeaderBar、每标签一个常驻 EditorWebView(spec D3)、
// 文档生命周期(打开/保存/恢复)、上下文菜单、状态栏、深色跟随、动作与加速键。
// 侧栏(工作区树/大纲)见 sidebar.rs;菜单构建见 menus.rs。
mod application_menu;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;
use gtk::pango;

use crate::bridge::command_router::{route, CommandRoute};
use crate::bridge::clipboard::{
    copy_content, paste_command, paste_status, read_clipboard, ClipboardKinds, ClipboardRead, CommandReply, CopyContent, CopyMode, PasteCommand,
    PasteStatus, SelectionExport,
};
use crate::bridge::messages::{EditorMessage, EditorMessageType, HostMessage};
use crate::bridge::read_only::{is_blocked, needs_confirmation, state_after_save_as, ReadOnlyState, Toggle};
use crate::bridge::session_state::EditorSessionState;
use crate::documents::conflict::{disk_matches, document_type_for, external_change, ConflictChoice, ExternalChange};
use crate::documents::store::write_document_as;
use crate::data::recovery::{discard_recovery, save_recovery, RecoveryEntry};
use crate::data::settings::{AppSettings, ExternalFileOpenMode};
use crate::data::settings::StatusBarCommandDisplayMode;
use crate::documents::controller::{EncodingDecision, ENCODING_CHOICES};
use crate::documents::encoding::{apply_newline, detect, detect_newline};
use crate::documents::drop::{classify, pasted_images};
use crate::documents::store::{read_document, write_document, DocumentSnapshot, WriteError};
use crate::editor::webview::{DownloadError, DownloadLimits, EditorWebView, WebContext};
use crate::export::render::RenderBay;
use crate::ui::context_menu;
use crate::bridge::command_payload::{
    code_language_at_text, insert_footnote_text, insert_image_text, is_http_url, reset_footnote_label_text, table_command_text,
};
use crate::documents::images::{
    finish_original, image_source, import_image, markdown_reference_path, read_local_original, suggested_image_name,
    unique_target, write_bytes_atomically, ImageOriginal, ImageSource, ImportError, ReadError, IMPORT_EXTENSIONS,
    MAX_ORIGINAL_BYTES,
};
use crate::ui::dialogs::{alert, guard_popover, pick_code_language, prompt_footnote, prompt_table_size, prompt_text, Prompt, SelectionGuard};
use crate::workspace::mutation::NewFileKind;
use crate::ui::export_dialog;
use webkit::prelude::WebViewExt;
use crate::ui::menu_model;
use crate::ui::menu_policy;
use crate::ui::menus;
use crate::ui::tab_menu;

/// 菜单栏每个顶层菜单各自的浮层,按顶层菜单的次序。浮层是 GTK 在设模型时建好的,直接挂在
/// 各自的顶层项底下;子菜单的浮层在更深一层,不在其列。
fn menu_bar_submenus(bar: &gtk::PopoverMenuBar) -> Vec<gtk::PopoverMenu> {
    let mut found = Vec::new();
    let mut item = bar.first_child();
    while let Some(entry) = item {
        let mut child = entry.first_child();
        while let Some(widget) = child {
            if let Some(popover) = widget.downcast_ref::<gtk::PopoverMenu>() {
                found.push(popover.clone());
            }
            child = widget.next_sibling();
        }
        item = entry.next_sibling();
    }
    found
}

/// `popover` 是菜单栏里第几个顶层菜单的浮层:它挂在那个顶层项底下,数一数顶层项前面
/// 还有几个兄弟。顶层菜单与模型的条目一一对应,这个序号就是模型里的那一段。
fn menu_bar_position(popover: &gtk::PopoverMenu) -> Option<usize> {
    let item = popover.parent()?;
    let bar = item.parent()?;
    if !bar.is::<gtk::PopoverMenuBar>() {
        return None;
    }
    let mut index = 0;
    let mut sibling = item.prev_sibling();
    while let Some(previous) = sibling {
        index += 1;
        sibling = previous.prev_sibling();
    }
    Some(index)
}

// 固定图形，避免系统主题把「保存」画成下载箭头。颜色沿用 GTK 按钮前景。
fn header_symbol(save: bool) -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::builder().content_width(16).content_height(16)
        .halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    icon.set_draw_func(move |area, cr, _, _| {
        let ink = area.color();
        cr.set_source_rgba(ink.red().into(), ink.green().into(), ink.blue().into(), ink.alpha().into());
        cr.set_line_width(1.5);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.set_line_cap(cairo::LineCap::Round);
        if save {
            cr.move_to(1.5, 1.5);
            cr.line_to(11.5, 1.5);
            cr.line_to(14.5, 4.5);
            cr.line_to(14.5, 14.5);
            cr.line_to(1.5, 14.5);
            cr.close_path();
            cr.rectangle(4.5, 1.5, 5.5, 4.0);
            cr.rectangle(4.5, 9.0, 7.0, 5.5);
        } else {
            cr.move_to(4.0, 4.5);
            cr.line_to(1.0, 8.0);
            cr.line_to(4.0, 11.5);
            cr.move_to(9.5, 2.0);
            cr.line_to(6.5, 14.0);
            cr.move_to(12.0, 4.5);
            cr.line_to(15.0, 8.0);
            cr.line_to(12.0, 11.5);
        }
        let _ = cr.stroke();
    });
    icon
}

fn install_tab_bar_actions(tab_bar: &adw::TabBar, view: &adw::TabView, lang: &str) -> (gtk::Button, gtk::MenuButton) {
    let new_tab_label = tr_text(lang, "新建标签");
    let new_tab = gtk::Button::from_icon_name("list-add-symbolic");
    new_tab.add_css_class("flat");
    new_tab.set_tooltip_text(Some(&new_tab_label));
    new_tab.update_property(&[gtk::accessible::Property::Label(&new_tab_label)]);
    new_tab.set_action_name(Some("win.newMarkdown"));

    let label = tr_text(lang, "所有标签");
    let button = gtk::MenuButton::builder()
        .direction(gtk::ArrowType::Down)
        .has_frame(false)
        .tooltip_text(&label)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&label)]);

    let popover = gtk::Popover::new();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    list.add_css_class("navigation-sidebar");
    list.bind_model(Some(&view.pages()), |item| {
        let page = item.downcast_ref::<adw::TabPage>().expect("tab view page");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        page.bind_property("selected", &check, "opacity")
            .transform_to(|_, selected: bool| Some(if selected { 1.0 } else { 0.0 }))
            .sync_create()
            .build();
        let title = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(36)
            .build();
        page.bind_property("title", &title, "label").sync_create().build();
        row.append(&check);
        row.append(&title);
        row.upcast()
    });
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_width(220)
        .max_content_height(360)
        .propagate_natural_width(true)
        .propagate_natural_height(true)
        .child(&list)
        .build();
    popover.set_child(Some(&scroll));
    let weak_view = view.downgrade();
    let weak_popover = popover.downgrade();
    list.connect_row_activated(move |_, row| {
        if let Some(view) = weak_view.upgrade() {
            view.set_selected_page(&view.nth_page(row.index()));
        }
        if let Some(popover) = weak_popover.upgrade() {
            popover.popdown();
        }
    });
    button.set_popover(Some(&popover));
    tab_bar.bind_property("is-overflowing", &button, "visible").sync_create().build();
    // 这两个按钮挂在标签条上:右键它们不是右键标签(见 ui::tab_menu 的 tab_at)。只剩一个标签时
    // 标签撑满整行、按钮摆在它上面,不记下来的话右键「新建标签」会弹出标签的菜单。
    tab_menu::mark_tab_bar_button(&new_tab);
    tab_menu::mark_tab_bar_button(&button);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    actions.append(&new_tab);
    actions.append(&button);
    tab_bar.set_end_action_widget(Some(&actions));
    (new_tab, button)
}

/// 状态栏下拉菜单。`options` 是可选项(标签与取值相同);`reset` 是分隔线之后的
/// 附加项(标签可以是翻译后的文案,取值是 `value`)。
fn install_status_choice_menu(
    button: &gtk::MenuButton,
    options: &[&'static str],
    reset: Option<(String, &'static str)>,
    show_other_value: bool,
    select: impl Fn(&str) + 'static,
) {
    let popover = gtk::Popover::new();
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.set_margin_top(6);
    list.set_margin_bottom(6);
    let select = Rc::new(select);
    let mut markers = Vec::new();

    let current = gtk::Label::new(None);
    let current_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    current_row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
    current_row.append(&current);
    current_row.set_margin_start(8);
    current_row.set_margin_end(8);
    current_row.set_margin_top(6);
    current_row.set_margin_bottom(6);
    current_row.set_visible(false);
    if show_other_value {
        list.append(&current_row);
    }

    // (显示文本, 取值, 是否参与「当前值」勾选)。附加项不参与勾选。
    let mut choices: Vec<(String, &'static str, bool)> = options
        .iter()
        .map(|&value| (value.to_string(), value, true))
        .collect();
    if let Some((label, value)) = reset {
        choices.push((label, value, false));
    }

    for (label, value, track) in choices {
        let label = label.as_str();
        if !track {
            list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.set_opacity(0.0);
        row.append(&check);
        row.append(&gtk::Label::new(Some(label)));
        if track {
            markers.push((value, check));
        }
        let item = gtk::Button::builder().has_frame(false).child(&row).build();
        item.update_property(&[gtk::accessible::Property::Label(label)]);
        let weak_button = button.downgrade();
        let select = select.clone();
        item.connect_clicked(move |_| {
            if let Some(button) = weak_button.upgrade() {
                button.popdown();
                if button.label().as_deref() != Some(value) {
                    select(value);
                }
            }
        });
        list.append(&item);
    }
    button.connect_label_notify(move |button| {
        let label = button.label();
        let mut matched = false;
        for (value, check) in &markers {
            let selected = label.as_deref() == Some(*value);
            check.set_opacity(if selected { 1.0 } else { 0.0 });
            matched |= selected;
        }
        let label = label.as_deref().unwrap_or("");
        current.set_text(label);
        current_row.set_visible(show_other_value && !matched && !label.is_empty());
    });
    popover.set_child(Some(&list));
    button.set_popover(Some(&popover));
    button.notify("label");
}

/// 会话清单条目(退出时由 app 层汇总)。
pub struct WindowSnapshot {
    pub tabs: Vec<String>,
    pub active_tab: usize,
}

/// 打开的文档被外部改动时,宿主与用户打交道的那一步。同一个标签同一时间只做一件事:
/// 问外部修改的对话框、保存冲突的对话框、按用户的意思重读磁盘,三者不叠加。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExternalChangeUi {
    /// 没有在处理什么。
    Idle,
    /// 「文件已在外部修改」正开着,等用户选。
    Asking,
    /// 上面那个框被保存冲突的对话框取代了(用户看到提示后直接按了保存)。
    Superseded,
    /// 用户选了重新加载,正在读盘。读完、更新基线之前不再问。
    Reloading,
    /// 保存冲突的对话框正开着。
    SaveConflict,
}

enum OpenedDocument {
    Alias(PathBuf),
    Read(std::io::Result<DocumentSnapshot>),
}

enum PendingOpen {
    File(PathBuf, TabOpenRequest),
    Reopen,
}

enum TabOpenRequest {
    Restore(Box<crate::data::session::ClosedTab>),
    Normal,
    External(ExternalFileOpenMode),
    Replace,
    ReadOnly,
    Workspace { query: Option<String> },
}

/// 每标签的文档状态(标签关闭即释放;WebView 常驻由 TabView 托管)。
struct TabState {
    page: adw::TabPage,
    webview: EditorWebView,
    startup_cover: gtk::Box,
    session: Rc<RefCell<EditorSessionState>>,
    document: RefCell<TabDocument>,
    /// dirty 后恢复快照防抖(glib 定时源 id;标签关闭时移除)。
    recovery_source: RefCell<Option<glib::SourceId>>,
    /// 该标签的 WebView 缩放(zoomWheel 驱动)。
    zoom: std::cell::Cell<f64>,
    /// 进行中的捏合手势的起点百分比(pinchZoom 的 began 记下、ended 清掉)。
    pinch_start_zoom: std::cell::Cell<Option<i32>>,
    /// 源码模式镜像(selectionChanged.sourceMode 驱动;大纲跳转分流用)。
    source_mode: std::cell::Cell<bool>,
    /// 页面 ready 携带的自生成占位 documentId(handle_editor_message 捕获,
    /// send_after_ready 的 ready 回调采纳重绑会话;对齐 Android)。
    frontend_ready_id: RefCell<Option<String>>,
    outline: RefCell<Vec<serde_json::Value>>,
    outline_position: std::cell::Cell<Option<i64>>,
    /// 最近一次 editorStatusChanged 载荷(状态栏/统计对话框数据源:字数、行列、块类型)。
    last_editor_status: RefCell<Option<serde_json::Value>>,
    /// 最近一次 commandStateChanged:actions 表与光标所在对象的上下文。
    /// 右键菜单的结构、菜单项的启用态、各编辑命令的前提条件都从这里读。
    command_state: RefCell<crate::bridge::command_state::CommandState>,
    close_after_save: std::cell::Cell<bool>,
    waiting_for_tab_position: std::cell::Cell<bool>,
    discarding_draft: std::cell::Cell<bool>,
    // 仅在确认移除原标签后，才允许等待中的打开请求替换它。
    replacement: RefCell<Option<futures_channel::oneshot::Sender<()>>>,
    /// 文件的外部变化问到哪一步了(见 ExternalChangeUi)。
    external_change_ui: std::cell::Cell<ExternalChangeUi>,
    /// 正开着的「文件已在外部修改」对话框:保存撞上外部修改时由冲突对话框取代它。
    external_change_dialog: RefCell<Option<adw::MessageDialog>>,
    /// 已经在状态栏说过的「文件已被外部删除」:同一条不重复说。
    noted_external_change: std::cell::Cell<Option<crate::documents::conflict::ExternalChange>>,
    /// 「只读模式」遇上有未保存的修改、用户选了保存:保存成功后转只读。
    read_only_after_save: std::cell::Cell<bool>,
    /// 重启编辑器在等内核的快照回包时的看门狗(回包到了或超时了就撤掉)。
    restart_watchdog: RefCell<Option<glib::SourceId>>,
    formatting: std::cell::Cell<bool>,
    /// 恢复文件跟随标签，不随 WebView 的 ready 握手或重启而换名。
    recovery_id: String,
    /// 接下来这次载入完成要报的状态(重新加载、切换编码):载入完成的回报是异步的,
    /// 不留话给它,这里设的状态栏会被那句「已加载」盖掉。None 表示照常报「已加载」。
    status_after_load: std::cell::RefCell<Option<String>>,
    workspace_query: RefCell<Option<String>>,
    /// 阅读位置与选区(会话恢复用):滚动位置与阅读锚点来自 requestSnapshot 的回包,
    /// 两份选区来自 selectionChanged。退出时随会话清单存盘。
    viewport: RefCell<crate::ui::session_viewport::Viewport>,
}

/// 重启编辑器向内核要快照时用的 requestId(回包在 handle_snapshot 里按它分派)。
const RESTART_SNAPSHOT_REQUEST: &str = "restart";
/// 关窗前为未保存的修改要快照时用的 requestId。
const CLOSE_SNAPSHOT_REQUEST: &str = "close";
/// 关窗等快照回包的时限:页面卡住、回包不来,到点照关。
const CLOSE_SNAPSHOT_TIMEOUT_MS: u64 = 1_000;
/// 关窗确认里选了「保存」之后等保存结果的时限:页面卡住、回包不来,到点中止关窗(窗口留着)。
/// 比一次正常的保存(取快照、写盘、回 markSaved)宽裕得多。
const CLOSE_SAVE_TIMEOUT_MS: u64 = 8_000;

struct TabDocument {
    path: Option<PathBuf>,
    disk: DocumentSnapshot,
    encoding: EncodingDecision,
    newline: crate::documents::encoding::NewLinePolicy,
    document_id: String,
    /// 文档类型(markdown/plainText;新建纯文本时与 md 区分)。
    document_type: String,
    dirty: bool,
    /// 等待 snapshot 回包的保存会话(有 requestId 的保存)。
    pending_save: bool,
    /// 恢复载入的内容(stylesApplied 后作为 loadDocument 正文,置脏)。
    recovered_markdown: Option<String>,
    /// 重启编辑器进行中:页面重载后等 stylesApplied 到了,把这些内容与状态放回去
    /// (见 ui::editor_restart)。None 表示没有在重启。
    pending_restart: Option<super::editor_restart::RestartSnapshot>,
    /// 未命名文档的序号:标签显示「未命名 N」(对齐 macOS);文档有路径后不再使用。
    untitled_sequence: Option<u32>,
    /// 只读模式:载入文档的那一刻随 readOnly 下发给内核;权限只读的文档是锁定的
    /// (见 bridge::read_only)。
    read_only: crate::bridge::read_only::ReadOnlyState,
    /// 另存为选好了落点、内容还没写出去:写盘时不比对基线(conflict::save_target)。
    save_as_path: Option<PathBuf>,
    /// 会话恢复出来的标签上次是在源码模式:首次载入时随 loadDocument 交下去,内核载入后
    /// 直接进源码模式。只在建标签后的那一次载入里读(stylesApplied 的回调只触发一次;
    /// 重启编辑器的回放自带源码模式,不走这里)。
    restored_source_mode: bool,
    /// 「转换并保存为此编码」进行中:内容写不进新编码时退回这个编码;None 表示没有在转换。
    /// 「转换并保存为此编码」之前的编码;写不进去时退回它。
    encoding_before_conversion: Option<EncodingDecision>,
}

impl TabDocument {
    fn save_format(&self) -> crate::data::recovery::SaveFormat {
        crate::data::recovery::SaveFormat::capture(self.encoding, &self.newline, self.document_type == "plainText")
    }
}

impl Default for TabDocument {
    fn default() -> Self {
        Self {
            path: None,
            disk: DocumentSnapshot::default(),
            encoding: EncodingDecision::utf8(),
            newline: crate::documents::encoding::NewLinePolicy::Lf,
            document_id: String::new(),
            document_type: "markdown".into(),
            dirty: false,
            pending_save: false,
            recovered_markdown: None,
            pending_restart: None,
            untitled_sequence: None,
            read_only: Default::default(),
            save_as_path: None,
            restored_source_mode: false,
            encoding_before_conversion: None,
        }
    }
}

struct SidebarAnimation {
    source: glib::SourceId,
    opening: bool,
}

pub struct AppWindow {
    window: adw::ApplicationWindow,
    context: WebContext,
    tabs: RefCell<adw::TabView>,
    /// 标签条:标签的右键菜单挂在它上面(见 ui::tab_menu)。
    tab_bar: adw::TabBar,
    /// 排着队等关闭的页面:一次只问一个,前一个真关掉了才轮到下一个;用户选「取消」就到此为止,
    /// 后面的留着(见 close_tabs)。
    close_queue: RefCell<Vec<adw::TabPage>>,
    /// 正开着的标签右键菜单:弹新的之前先把它收掉。
    tab_menu_popover: RefCell<Option<gtk::Popover>>,
    /// 标题栏:主菜单显示成菜单栏时,它的标题控件换成菜单栏(见 apply_menu_bar_form)。
    header: gtk::HeaderBar,
    source_button: gtk::Button,
    save_action: gio::SimpleAction,
    /// 主菜单的汉堡按钮;显示成菜单栏时隐藏。
    hamburger: gtk::MenuButton,
    /// 菜单栏形态的主菜单(见 install_menu_bar):顶层菜单只建一次,每个顶层菜单弹出时把它
    /// 那一层换成按此刻的现状新建的模型。第一次用到时才建(见 menu_bar_loaded)。
    menu_bar: gtk::PopoverMenuBar,
    menu_bar_loaded: std::cell::Cell<bool>,
    application_menu: application_menu::MenuSync,
    /// 菜单栏里正开着的那个顶层菜单的选区看护。浮层是长命的,上一次的看护对着当时的活动标签,
    /// 所以每次弹出都重新挂;记下它是哪个浮层的,别的浮层收起时不收走新的。
    menu_bar_guard: RefCell<Option<(glib::WeakRef<gtk::PopoverMenu>, SelectionGuard)>>,
    /// 指针进了菜单栏时布的选区看护(GTK 一见指针就把焦点交给顶层菜单,编辑器会失焦)。
    menu_bar_hover_guard: RefCell<Option<SelectionGuard>>,
    /// 标签状态按 TabPage 指针索引。
    tab_states: RefCell<Vec<Rc<TabState>>>,
    loading_recoveries: RefCell<std::collections::HashSet<String>>,
    restore_waiters: RefCell<Option<Vec<futures_channel::oneshot::Sender<()>>>>,
    pending_opens: RefCell<VecDeque<PendingOpen>>,
    opening: std::cell::Cell<bool>,
    status_text: RefCell<gtk::Label>,
    /// 临时命令状态文本的清空定时器(Temporary 模式)。
    status_timeout: RefCell<Option<glib::SourceId>>,
    /// 状态栏右区控件(可见性由 settings.status_bar 驱动)。
    sidebar_toggle_button: RefCell<gtk::Button>,
    character_count_button: RefCell<gtk::Button>,
    block_type_label: RefCell<gtk::Label>,
    position_label: RefCell<gtk::Label>,
    encoding_button: RefCell<gtk::MenuButton>,
    newline_button: RefCell<gtk::MenuButton>,
    mode_button: RefCell<gtk::Button>,
    zoom_button: RefCell<gtk::MenuButton>,
    settings: Rc<RefCell<AppSettings>>,
    /// 当前打开的右键菜单(防消息多播导致重复弹出;关闭时凭它认出被关的是不是当前菜单)。
    active_context_menu: RefCell<Option<context_menu::OpenMenu>>,

    sidebar: Rc<super::sidebar::Sidebar>,
    paned: gtk::Paned,
    outline_split: gtk::Paned,
    outline_width: std::cell::Cell<i32>,
    /// 新建标签与「所有标签」按钮(语言切换时更新工具提示)。
    new_tab_button: gtk::Button,
    all_tabs_button: gtk::MenuButton,
    /// 侧栏显示时记忆的宽度(隐藏切换用)。
    sidebar_width_memory: std::cell::Cell<i32>,
    sidebar_animation: RefCell<Option<SidebarAnimation>>,
    /// 界面语言(设置显式值或 glib locale 解析)。语言可在偏好设置里运行时切换。
    lang: RefCell<String>,
    /// 段落专注模式开关(内核 setEditorFocusMode 的状态,宿主负责记住)。
    focus_mode: std::cell::Cell<bool>,
    /// 打字机模式开关(内核 setEditorTypewriterMode 的状态)。
    typewriter_mode: std::cell::Cell<bool>,
    /// 状态栏容器(状态栏开关和最简模式要显示/隐藏它)。
    status_bar: gtk::Box,
    /// 最简模式开关;退出时恢复进入前的侧栏与状态栏可见性。
    minimal_mode: std::cell::Cell<bool>,
    minimal_restore: std::cell::Cell<(bool, bool)>,
    /// 最近关闭的标签路径,供「重新打开关闭的标签」。
    /// 已关闭的标签(最近的在末尾,最多 20 条):供「重新打开关闭的标签」,
    /// 退出时随会话清单存盘。
    closed_tabs: RefCell<Vec<crate::data::session::ClosedTab>>,
    /// 本次运行的会话存档(app 层注入;见 data::session::SessionArchive)。窗口收到关闭
    /// 请求时把最后的会话记录交进去,并从窗口表移除。没有注入(探针)就什么都不做。
    session_archive: RefCell<Option<Rc<crate::data::session::SessionArchive>>>,
    /// 会话恢复带来「上次是最大化的」:窗口显示之后由 app 层调 restore_maximized_if_needed。
    restore_maximized: std::cell::Cell<bool>,
    restore_origin: std::cell::Cell<Option<(i32, i32)>>,
    /// 等着下一次载入完成时说的那句(启动时「上次工作区不可用」的提示):载入完成时
    /// 状态栏会报「已加载」,不留话给它,提示就被盖掉了。只管接下来建的那个标签。
    startup_notice: RefCell<Option<String>>,
    /// 关窗已经放行(见 request_close):再来的关闭请求直接放过去。
    closing: std::cell::Cell<bool>,
    /// 关窗在等几个恢复快照落盘;关窗的看门狗(回包不来也到点放行)。
    close_snapshots: std::cell::Cell<usize>,
    close_watchdog: RefCell<Option<glib::SourceId>>,
    /// 关窗(或退出)正在逐个问未保存的标签:还没问完。问着的时候再来的关闭请求不重复发问。
    close_asking: std::cell::Cell<bool>,
    /// 关窗 / 退出里用户已经答了「不保存」、但还没真的丢掉的标签。全部问完才一起丢:
    /// 中途点了取消,窗口留着,这些修改照旧是未保存的。
    close_discard_pending: RefCell<Vec<Rc<TabState>>>,
    /// 关窗确认里选了「保存」:保存完成之后接着问的「已问过」列表;保存存成了才用得上。
    close_save_next: RefCell<Option<Rc<Vec<Rc<TabState>>>>>,
    /// 关窗确认的结局:「退出」等着知道一扇窗口是关掉了还是被用户留下了(见 set_close_observer)。
    close_observer: RefCell<Option<CloseObserver>>,
    /// 关窗确认里选了「保存」之后的看门狗(见 close_prompt_answered);保存结果到了就撤。
    close_save_watchdog: RefCell<Option<glib::SourceId>>,
    /// 工作区根(供 watcher 重扫)。
    workspace_root: Rc<RefCell<Option<PathBuf>>>,
    /// 工作区监视器(保持存活维持 inotify 订阅)。
    watcher: RefCell<Option<crate::workspace::watcher::WorkspaceWatcher>>,
    /// 监视器回调(notify 线程)置位,主循环 500ms 轮询消费——Rc 非 Send 的桥接。
    needs_rescan: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// 打开的文档所在目录的监视器(标签增删或文档改路径时重建)。
    document_watcher: RefCell<Option<crate::documents::watch::DocumentWatcher>>,
    /// 文档目录有动静(notify 线程)置位,同一个 500ms 轮询消费。
    documents_changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    find_bar: gtk::SearchBar,
    find_entry: gtk::SearchEntry,
    /// 替换输入框与两个替换按钮(替换面板收起时整行隐藏)。
    find_replace_row: gtk::Box,
    find_replace_entry: gtk::SearchEntry,
    find_replace_one: gtk::Button,
    find_replace_all: gtk::Button,
    /// 区分大小写 / 全字匹配 / 展开替换面板三个开关。
    find_case: gtk::ToggleButton,
    find_whole: gtk::ToggleButton,
    find_replace_toggle: gtk::ToggleButton,
    /// 查找栏的「当前 / 总数」(内核 findResult 报来;没有结果时为空)。
    find_count: gtk::Label,
    /// 边输入边查的防抖定时器。
    find_debounce: RefCell<Option<glib::SourceId>>,
    windows: Rc<RefCell<Vec<Rc<AppWindow>>>>,
    /// 未命名文档计数(每个窗口独立、单调递增;对齐 macOS TabStore.untitledCounter)。
    untitled_counter: std::cell::Cell<u32>,
    /// 已打开的恢复对话框(弱引用;关闭时清空,避免菜单重复点击时弹出多个)。
    recovery_dialog: RefCell<Option<gtk::glib::WeakRef<gtk::Dialog>>>,
    /// 已打开的导出窗口(强引用;窗口关闭时清空,导出窗口随之释放)。
    export_dialog: RefCell<Option<Rc<export_dialog::Dialog>>>,
    /// 离屏渲染位:PDF 与长图在这里渲染(1×1,叠在主内容上,看不见)。
    export_bay: Rc<RenderBay>,
    /// 等待内核回包的导出请求:requestId → 回调。
    export_requests: RefCell<std::collections::HashMap<String, ExportHtmlCallback>>,
    export_request_seq: std::cell::Cell<u64>,
    /// 等待内核 commandResult 回包的命令:requestId → 回调。
    command_requests: RefCell<std::collections::HashMap<String, CommandResultCallback>>,
    command_request_seq: std::cell::Cell<u64>,
    /// 等待内核 selectionExport 回包的复制请求:requestId → 回调。
    selection_export_requests: RefCell<std::collections::HashMap<String, SelectionExportCallback>>,
    selection_export_seq: std::cell::Cell<u64>,
    /// 等待内核 mermaidImageExport 回包的「图表另存为」请求:requestId → 请求的格式与回调。
    mermaid_export_requests: RefCell<std::collections::HashMap<String, MermaidExportRequest>>,
    mermaid_export_seq: std::cell::Cell<u64>,
    /// 等待内核 commandResult 回包的粘贴命令:requestId → 发命令时的状态。
    paste_requests: RefCell<std::collections::HashMap<String, PastePending>>,
    /// 主菜单每个命令各自的动作(`win.menu-<id>`),按命令 id 索引。菜单项的可点与勾选
    /// 都落在动作上:重建菜单模型时统一刷新它们的 enabled 与状态(见 refresh_menu_actions)。
    menu_actions: RefCell<std::collections::HashMap<String, gio::SimpleAction>>,
    /// 已打开的偏好窗口(弱引用:窗口里的回调持有 AppWindow,不能在这里形成强引用环)。
    preferences_window: RefCell<Option<glib::WeakRef<adw::PreferencesWindow>>>,
    /// 偏好窗口下次打开时停在哪一页(语言切换或恢复默认后重建也保留这一页)。
    preferences_page: std::cell::Cell<usize>,
    /// 周期保存/恢复巡检;间隔由 settings.snapshot_interval_seconds 决定,改设置后重排。
    maintenance_source: RefCell<Option<glib::SourceId>>,
    /// 上一次活动标签:切换时按 TabSwitchSavePolicy 保存或补恢复快照。
    last_active_page: RefCell<Option<adw::TabPage>>,
}

/// 「图片另存为」读原始数据的失败:本地读取的,或网络下载的。
#[derive(Debug)]
enum ImageReadFailure {
    Read(ReadError),
    Download(DownloadError),
}

/// 导出 HTML 请求的回调(内核 exportContent 回包,或超时)。
type ExportHtmlCallback = Box<dyn FnOnce(Result<String, String>)>;

/// 等待内核回包的命令的回调(commandResult 的 success;超时按失败)。
type CommandResultCallback = Box<dyn FnOnce(bool)>;

/// 关窗确认的结局(true:窗口关掉了;false:用户留下了它)。「退出」等着一扇窗的结果,
/// 再决定关下一扇还是就此停下。
pub(crate) type CloseObserver = Box<dyn Fn(bool)>;

/// 等待内核 selectionExport 回包的复制请求(回包,或超时)。
type SelectionExportCallback = Box<dyn FnOnce(Rc<AppWindow>, Result<SelectionExport, ()>)>;

/// 「图表另存为」拿到内核渲染的图之后的去向(回包,或超时)。
type MermaidExportCallback = Box<
    dyn FnOnce(Rc<AppWindow>, Result<crate::documents::mermaid_export::DiagramImage, crate::documents::mermaid_export::ExportError>),
>;

/// 等待内核 mermaidImageExport 回包的「图表另存为」请求:请求的格式与回调。
/// 回包按那个格式校验;失败的原因见 `MermaidExportError`。
type MermaidExportRequest = (crate::documents::mermaid_export::DiagramFormat, MermaidExportCallback);

/// 粘贴命令发出去那一刻的状态:内核的 commandResult 回来之后据此挑提示。
#[derive(Debug, Clone, Copy)]
struct PastePending {
    source_mode: bool,
    requests_formatted: bool,
}

/// 从剪贴板读 HTML 的上限:再大的内容读到这个字节数为止。
const MAX_CLIPBOARD_HTML_BYTES: usize = 64 * 1024 * 1024;

/// 一次粘贴的已知条件。读剪贴板是异步的,几个阶段之间靠它传递。
#[derive(Debug, Clone, Copy)]
struct PasteRequest {
    kinds: ClipboardKinds,
    source_mode: bool,
    plain_only: bool,
}

/// 「粘贴」的几个阶段,按优先级排列。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PasteStage {
    Files,
    Bitmap,
    Text,
}

/// 系统剪贴板此刻有什么(由它声明的格式得出)。GDK 把能转换成的类型并进了格式表,
/// 所以文件管理器复制出来的文件、别的应用放的图片在这里都认得出,不分本进程还是别的进程写的。
fn clipboard_kinds(clipboard: &gdk::Clipboard) -> ClipboardKinds {
    let formats = clipboard.formats();
    ClipboardKinds {
        files: formats.contains_type(gdk::FileList::static_type()),
        bitmap: formats.contains_type(gdk::Texture::static_type()),
        text: formats.contains_type(glib::types::Type::STRING),
        html: formats.contain_mime_type("text/html"),
    }
}

/// 剪贴板里的文件列表换成本地路径(远程位置上的文件没有路径,跳过)。
fn file_list_paths(value: &glib::Value) -> Vec<PathBuf> {
    value
        .get::<gdk::FileList>()
        .map(|list| list.files().into_iter().filter_map(|file| file.path()).collect())
        .unwrap_or_default()
}

/// 读剪贴板里的纯文本(没有或读不到时为 None)交给 `next`;最多等 10 秒,见 bridge::clipboard::read_clipboard。
fn read_clipboard_plain(clipboard: &gdk::Clipboard, next: impl FnOnce(ClipboardRead<String>) + 'static) {
    read_clipboard(
        |done| clipboard.read_text_async(None::<&gio::Cancellable>, move |result| done(result.ok().flatten().map(|text| text.to_string()))),
        next,
    );
}

/// 导出所需的当前文档信息(活动标签)。
#[derive(Clone)]
pub(crate) struct ExportSource {
    pub document_id: String,
    pub display_name: String,
    pub path: Option<PathBuf>,
    pub webview: EditorWebView,
    pub context: WebContext,
}

impl ExportSource {
    /// 文档所在目录:相对路径的本地图片按它解析。
    pub fn document_dir(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }
}

/// 恢复快照防抖间隔(对齐 settings.snapshot_interval_seconds 的下限用法:脏即定时落)。
const RECOVERY_DEBOUNCE_MS: u64 = 3_000;

/// 重启编辑器时等内核快照回包的上限。页面不响应时拿不到当前内容,就不能重载——
/// 重载了却放不回内容,未保存的修改就没了。等到这个上限就作罢并说明。
const RESTART_SNAPSHOT_TIMEOUT_MS: u64 = 2_000;

/// 侧栏宽度下限的保底值:侧栏内容的最小宽度通常更小,但比这更窄时文案已经开始挤。
pub const SIDEBAR_MIN_WIDTH: i32 = 232;

/// 编辑器的最小宽度:侧栏再宽也不能把编辑器挤到比这更窄(对齐 macOS SidebarLayout)。
pub const EDITOR_MIN_WIDTH: i32 = 420;

/// 窗口的默认大小:没记下过尺寸(第一次运行、清单里没有)时用它。
const DEFAULT_WINDOW_WIDTH: i32 = 1100;
const DEFAULT_WINDOW_HEIGHT: i32 = 760;

/// 侧栏允许的宽度范围:下限为侧栏内容最小宽度与保底值取大;上限为总宽减去编辑器
/// 最小宽度(对齐 macOS `SidebarLayout.maximumSidebarWidth`),窗口很窄时至少等于下限。
pub fn sidebar_width_range(sidebar_min_width: i32, total_width: i32) -> (i32, i32) {
    let min_width = sidebar_min_width.max(SIDEBAR_MIN_WIDTH);
    let max_width = (total_width - EDITOR_MIN_WIDTH).max(min_width);
    (min_width, max_width)
}

/// 恢复到窗口里的侧栏宽度:窗口总宽未知时(刚构建)按默认窗口宽度钳制,
/// 保存值比上限大时(老版本存下的大值、或窗口后来变窄了)收到上限。
pub fn sidebar_width_for_window(saved_width: i32, sidebar_min_width: i32, total_width: i32) -> i32 {
    let total_width = if total_width > 0 { total_width } else { DEFAULT_WINDOW_WIDTH };
    let (min_width, max_width) = sidebar_width_range(sidebar_min_width, total_width);
    saved_width.clamp(min_width, max_width)
}

/// 捏合缩放后的百分比:起点百分比乘以手势的累计倍率,取整后夹在缩放范围内
/// (公式对齐 macOS EditorGestureZoomPolicy.pinchZoom,范围取本端的 50%–300%)。
/// 倍率不是有限正数时保持原样。
/// 会话恢复时在线程池里读回来的一个标签(见 load_session_tab)。
#[derive(Clone)]
struct LoadedTab {
    path: Option<PathBuf>,
    snapshot: DocumentSnapshot,
    recovered_markdown: Option<String>,
    read_only: bool,
    restore: super::session_viewport::RestoreTab,
}

/// 读一个会话标签恢复时要用的内容:磁盘上的文件、恢复快照。读不到的按
/// data::session::restore_plan 的规则决定建不建、拿什么建。
fn load_session_tab(record: &crate::data::session::SessionTab) -> Option<LoadedTab> {
    // 工作区重命名、删除或另存为后，会话清单可能还指向旧位置。
    // 草稿正文、路径和保存格式取自同一份原子快照，None 也表示已解除关联。
    let draft = record.document_id.as_deref().filter(|_| record.dirty)
        .and_then(|id| crate::data::recovery::read_recovery(&crate::app::recovery_dir(), id));
    let path = draft.as_ref().map_or(record.path.as_deref(), |entry| entry.path.as_deref()).map(PathBuf::from);
    let from_disk_snapshot = path.as_ref().and_then(|path| read_document(path).ok());
    let plan = crate::data::session::restore_plan(record, draft.is_some(), from_disk_snapshot.is_some());
    let mut restore = super::session_viewport::restore_tab_of(record);
    if let Some(format) = draft.as_ref().and_then(|entry| entry.save_format.clone()) {
        restore.detached_plain_text = format.plain_text;
        restore.save_format = Some(format);
    }
    let (snapshot, recovered_markdown) = match plan.content {
        crate::data::session::RestoreContent::Skip => {
            log::info!("[session] nothing left to restore for {:?}", record.path);
            return None;
        }
        crate::data::session::RestoreContent::FromSnapshot => {
            (from_disk_snapshot.unwrap_or_default(), draft.map(|entry| entry.markdown))
        }
        crate::data::session::RestoreContent::FromDisk => (from_disk_snapshot?, None),
        crate::data::session::RestoreContent::Blank => (DocumentSnapshot::default(), None),
    };
    Some(LoadedTab {
        path: if matches!(plan.content, crate::data::session::RestoreContent::Blank) { None } else { path },
        snapshot,
        recovered_markdown,
        read_only: record.read_only,
        restore,
    })
}

pub fn pinch_zoom_percent(start_percent: i32, scale: f64) -> i32 {
    if !scale.is_finite() || scale <= 0.0 {
        return start_percent;
    }
    ((start_percent as f64) * scale).round().clamp(50.0, 300.0) as i32
}

/// 按界面语言查文案(缺键回退原文)。
fn tr_text(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 按界面语言取带占位的文案(%@ / %d 依次取 args)。
fn tr_fmt(lang: &str, key: &str, args: &[&dyn std::fmt::Display]) -> String {
    crate::l10n::trf(lang, key, args)
}

impl AppWindow {
    /// 按窗口的界面语言查文案(缺键回退原文)。
    pub(crate) fn tr_text(&self, key: &str) -> String {
        tr_text(&self.lang(), key)
    }

    /// 按窗口的界面语言取带占位的文案(%@ / %d 依次取 args)。
    pub(crate) fn tr_fmt(&self, key: &str, args: &[&dyn std::fmt::Display]) -> String {
        tr_fmt(&self.lang(), key, args)
    }

}

/// 内核 blockType → 状态栏显示名(对齐 macOS blockTypeDisplayName 精简集)。
fn block_type_display_name(lang: &str, block_type: &str) -> String {
    match block_type {
        "paragraph" => tr_text(lang, "段落"),
        "codeBlock" => tr_text(lang, "代码块"),
        "heading" => tr_text(lang, "标题"),
        "heading1" => tr_text(lang, "标题 1"),
        "heading2" => tr_text(lang, "标题 2"),
        "heading3" => tr_text(lang, "标题 3"),
        "heading4" => tr_text(lang, "标题 4"),
        "heading5" => tr_text(lang, "标题 5"),
        "heading6" => tr_text(lang, "标题 6"),
        "blockquote" => tr_text(lang, "引用"),
        "listItem" | "bulletList" | "orderedList" | "taskList" => tr_text(lang, "列表"),
        "table" => tr_text(lang, "表格"),
        "mathBlock" => tr_text(lang, "公式"),
        "mermaid" => "Mermaid".into(),
        "frontMatter" => "Front Matter".into(),
        "" => "—".into(),
        other => other.into(),
    }
}

/// 「图表另存为」里格式按钮上的字,也是保存框里文件类型的名字(两端一致;格式名不翻译)。
/// PNG 是 2 倍尺寸出图(内核 exportMermaidImage 的 outputWidth = width * 2)。
fn mermaid_format_label(format: crate::documents::mermaid_export::DiagramFormat) -> String {
    match format {
        crate::documents::mermaid_export::DiagramFormat::Png => "PNG (2×)".into(),
        crate::documents::mermaid_export::DiagramFormat::Svg => "SVG".into(),
    }
}

/// 格式对话框的响应 id → 格式。响应 id 就是格式的内核名;「取消」与关掉对话框都不是格式。
fn mermaid_format_of_response(response: &str) -> Option<crate::documents::mermaid_export::DiagramFormat> {
    crate::documents::mermaid_export::DIAGRAM_FORMATS
        .into_iter()
        .find(|format| format.kernel_name() == response)
}

/// 「图表另存为」没拿到图时给用户看的一句。内核自己报的错原样带上(消息是内核的英文,
/// 两端也一样);超时与载荷损坏各有一句。
fn mermaid_export_failure_text(
    lang: &str,
    error: &crate::documents::mermaid_export::ExportError,
) -> String {
    use crate::documents::mermaid_export::ExportError;
    match error {
        ExportError::Reported(message) => tr_fmt(lang, "图片另存为失败：%@", &[message]),
        ExportError::TimedOut => tr_text(lang, "图像导出超时"),
        // 载荷坏了、数据不是声明的格式、超过大小上限:都不是用户能处理的事,报同一句。
        ExportError::Malformed | ExportError::TooLarge => tr_fmt(lang, "图片另存为失败：%@", &[&tr_text(lang, "导出的图片数据无效。")]),
    }
}

/// 在窗口上注册了专用 action、自己挂加速键的命令(其余命令统一走 win.command::<id>)。
/// 有专用动作的命令:键在快捷键表里,但不走 `win.command::<id>`,各自由专用动作挂加速键
/// (export、print、openFolder、toggleSidebar 在下面逐一挂;closeWindow 挂到 win.close-window)。
const DEDICATED_ACTIONS: [&str; 6] = ["quit", "export", "print", "openFolder", "toggleSidebar", "closeWindow"];

impl AppWindow {
    pub fn new(
        app: &adw::Application,
        context: &WebContext,
        settings: Rc<RefCell<AppSettings>>,
        windows: Rc<RefCell<Vec<Rc<AppWindow>>>>,
    ) -> Rc<Self> {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("MarkLeaf")
            .default_width(DEFAULT_WINDOW_WIDTH)
            .default_height(DEFAULT_WINDOW_HEIGHT)
            .build();

        let tab_view = adw::TabView::new();
        tab_view.add_css_class("view");
        // WebKit can report a zero minimum height; give the active page the
        // space left below the tab bar.
        tab_view.set_vexpand(true);
        let tab_bar = adw::TabBar::builder().view(&tab_view).autohide(false).build();
        // 界面语言:设置显式值或 glib locale 解析(菜单/工具提示/状态文案用)。
        let lang = crate::l10n::resolve_language(&settings.borrow().display_language);
        let (new_tab_button, all_tabs_button) = install_tab_bar_actions(&tab_bar, &tab_view, &lang);

        // 状态栏:左(侧栏按钮+命令状态文本)+弹性+右(字数/块类型/位置/编码/换行/模式/缩放)。
        let status_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        status_bar.set_margin_start(10);
        status_bar.set_margin_end(10);
        status_bar.set_margin_top(3);
        status_bar.set_margin_bottom(3);

        let sidebar_toggle_button = gtk::Button::from_icon_name("sidebar-show-symbolic");
        sidebar_toggle_button.set_tooltip_text(Some(&tr_text(&lang, "显示侧栏")));
        sidebar_toggle_button.add_css_class("flat");
        let status_label = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        let status_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        status_spacer.set_hexpand(true);

        let character_count_button = gtk::Button::new();
        character_count_button.add_css_class("flat");
        character_count_button.set_tooltip_text(Some(&tr_text(&lang, "文档统计")));
        let block_type_label = gtk::Label::default();
        let position_label = gtk::Label::default();

        let make_menu_button = |label: &str, tip: &str| {
            gtk::MenuButton::builder()
                .label(label)
                .has_frame(false)
                .tooltip_text(tip)
                .build()
        };
        let encoding_button = make_menu_button("", &tr_text(&lang, "编码"));
        let newline_button = make_menu_button("", &tr_text(&lang, "换行符"));
        let mode_button = gtk::Button::with_label(&tr_text(&lang, "可视化"));
        mode_button.add_css_class("flat");
        mode_button.set_tooltip_text(Some(&tr_text(&lang, "切换编辑模式")));
        let zoom_button = make_menu_button("100%", &tr_text(&lang, "设置缩放"));

        status_bar.append(&sidebar_toggle_button);
        status_bar.append(&status_label);
        status_bar.append(&status_spacer);
        status_bar.append(&character_count_button);
        status_bar.append(&block_type_label);
        status_bar.append(&position_label);
        status_bar.append(&encoding_button);
        status_bar.append(&newline_button);
        status_bar.append(&mode_button);
        status_bar.append(&zoom_button);

        // 查找面板:宿主侧输入,向内核发 findText/findNext/findPrev/findClose。
        let find_search_bar = gtk::SearchBar::builder().show_close_button(true).build();
        let find_entry = gtk::SearchEntry::new();
        find_entry.set_placeholder_text(Some(&tr_text(&lang, "查找")));
        let find_next = gtk::Button::from_icon_name("go-down-symbolic");
        let find_prev = gtk::Button::from_icon_name("go-up-symbolic");
        let find_close = gtk::Button::from_icon_name("window-close-symbolic");
        let find_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        find_box.append(&find_entry);
        find_box.append(&find_prev);
        find_box.append(&find_next);
        let find_count = gtk::Label::builder().name("find-count").width_chars(9).build();
        find_box.append(&find_count);
        find_box.append(&find_close);
        // 选项与替换行:第一行是大小写 / 全字 / 展开替换;第二行是替换输入与两个按钮。
        let find_case = gtk::ToggleButton::builder().label(tr_text(&lang, "Aa")).tooltip_text(tr_text(&lang, "区分大小写")).build();
        let find_whole = gtk::ToggleButton::builder().label(tr_text(&lang, "W")).tooltip_text(tr_text(&lang, "全字匹配")).build();
        let find_replace_toggle = gtk::ToggleButton::builder().label(tr_text(&lang, "替换")).build();
        find_case.add_css_class("flat");
        find_whole.add_css_class("flat");
        find_replace_toggle.add_css_class("flat");
        let options_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        options_row.append(&find_box);
        options_row.append(&find_case);
        options_row.append(&find_whole);
        options_row.append(&find_replace_toggle);
        let find_replace_entry = gtk::SearchEntry::new();
        find_replace_entry.set_placeholder_text(Some(&tr_text(&lang, "替换为")));
        find_replace_entry.set_hexpand(true);
        let find_replace_one = gtk::Button::with_label(&tr_text(&lang, "替换"));
        find_replace_one.set_widget_name("find-replace-one");
        let find_replace_all = gtk::Button::with_label(&tr_text(&lang, "全部替换"));
        find_replace_all.set_widget_name("find-replace-all");
        let replace_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        replace_box.append(&find_replace_entry);
        replace_box.append(&find_replace_one);
        replace_box.append(&find_replace_all);
        replace_box.set_visible(false);
        let find_shell = gtk::Box::new(gtk::Orientation::Vertical, 4);
        find_shell.append(&options_row);
        find_shell.append(&replace_box);
        find_search_bar.set_child(Some(&find_shell));

        // HeaderBar:打开/保存/菜单/源码切换/缩放。
        let header = gtk::HeaderBar::new();
        let open_button = gtk::Button::from_icon_name("document-open-symbolic");
        let save_button = gtk::Button::new();
        save_button.set_child(Some(&header_symbol(true)));
        save_button.add_css_class("image-button");
        let source_button = gtk::Button::new();
        source_button.add_css_class("image-button");
        let menu_button = gtk::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        let workspace_root: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        // 主菜单的模型不在这里建:那时窗口还没装配好,取不到现状。每次弹出时重建,
        // 见 guard_main_menu。
        let tr_open = tr_text(&lang, "打开");
        let tr_save = tr_text(&lang, "保存");
        open_button.set_action_name(Some("win.open"));
        save_button.set_action_name(Some("win.save"));
        source_button.set_action_name(Some("win.sourceMode"));
        open_button.set_tooltip_text(Some(&tr_open));
        save_button.set_tooltip_text(Some(&tr_save));
        save_button.update_property(&[gtk::accessible::Property::Label(&tr_save)]);
        header.pack_start(&open_button);
        header.pack_start(&save_button);
        header.pack_start(&source_button);
        header.pack_end(&menu_button);

        let sidebar = super::sidebar::Sidebar::new(&lang, settings.clone());
        let tab_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        tab_box.append(&tab_bar);
        tab_box.append(&tab_view);
        // Paned 分隔条可拖拽调整侧栏宽度(OverlaySplitView 不支持)。
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_start_child(Some(&sidebar.root));
        let outline_split = gtk::Paned::new(gtk::Orientation::Horizontal);
        outline_split.set_start_child(Some(&tab_box));
        outline_split.set_end_child(Some(&sidebar.right_outline));
        outline_split.set_resize_end_child(false);
        outline_split.set_shrink_end_child(false);
        outline_split.set_shrink_start_child(false);
        paned.set_end_child(Some(&outline_split));
        // 不许把侧栏压扁:GTK 自己守住侧栏的最小宽度,拖到头分隔条停在最小值上。
        // (允许收缩时拖到最左会得到 position=0 而侧栏并没变窄,等于把侧栏关掉。)
        // 调整窗口大小时优先伸缩编辑区，保留用户拖出的侧栏宽度。
        paned.set_resize_start_child(false);
        paned.set_shrink_start_child(false);
        paned.set_position(sidebar_width_for_window(settings.borrow().sidebar_width, sidebar.min_width(), 0));

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&header);
        content.append(&find_search_bar);
        content.append(&paned);
        content.append(&status_bar);
        // 导出用的离屏渲染位叠在左上角(1×1、裁切),不占布局。
        let export_bay = Rc::new(RenderBay::new());
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&content));
        overlay.add_overlay(export_bay.widget());
        window.set_content(Some(&overlay));

        let sidebar_for_handler = sidebar.clone();

        let initial_sidebar_width = sidebar_width_for_window(settings.borrow().sidebar_width, sidebar.min_width(), 0);
        let this = Rc::new(Self {
            window,
            context: context.clone(),
            tabs: RefCell::new(tab_view),
            tab_bar,
            close_queue: RefCell::new(Vec::new()),
            tab_menu_popover: RefCell::new(None),
            header,
            source_button,
            save_action: gio::SimpleAction::new("save", None),
            hamburger: menu_button.clone(),
            menu_bar: gtk::PopoverMenuBar::from_model(None::<&gio::MenuModel>),
            menu_bar_loaded: std::cell::Cell::new(false),
            application_menu: Default::default(),
            menu_bar_guard: RefCell::new(None),
            menu_bar_hover_guard: RefCell::new(None),
            tab_states: RefCell::new(Vec::new()),
            loading_recoveries: RefCell::default(),
            restore_waiters: RefCell::new(None),
            pending_opens: RefCell::new(VecDeque::new()),
            opening: std::cell::Cell::new(false),
            status_text: RefCell::new(status_label),
            status_timeout: RefCell::new(None),
            sidebar_toggle_button: RefCell::new(sidebar_toggle_button),
            character_count_button: RefCell::new(character_count_button),
            block_type_label: RefCell::new(block_type_label),
            position_label: RefCell::new(position_label),
            encoding_button: RefCell::new(encoding_button),
            newline_button: RefCell::new(newline_button),
            mode_button: RefCell::new(mode_button),
            zoom_button: RefCell::new(zoom_button),
            settings,
            active_context_menu: RefCell::new(None),
            sidebar,
            paned: paned.clone(),
            outline_split,
            outline_width: std::cell::Cell::new(260),
            new_tab_button,
            all_tabs_button,
            sidebar_width_memory: std::cell::Cell::new(initial_sidebar_width),
            sidebar_animation: RefCell::new(None),
            lang: RefCell::new(lang),
            focus_mode: std::cell::Cell::new(false),
            typewriter_mode: std::cell::Cell::new(false),
            status_bar: status_bar.clone(),
            minimal_mode: std::cell::Cell::new(false),
            minimal_restore: std::cell::Cell::new((true, true)),
            closed_tabs: RefCell::new(Vec::new()),
            session_archive: RefCell::new(None),
            restore_maximized: std::cell::Cell::new(false),
            restore_origin: std::cell::Cell::new(None),
            startup_notice: RefCell::new(None),
            closing: std::cell::Cell::new(false),
            close_snapshots: std::cell::Cell::new(0),
            close_watchdog: RefCell::new(None),
            close_asking: std::cell::Cell::new(false),
            close_discard_pending: RefCell::new(Vec::new()),
            close_save_next: RefCell::new(None),
            close_observer: RefCell::new(None),
            close_save_watchdog: RefCell::new(None),
            workspace_root,
            watcher: RefCell::new(None),
            needs_rescan: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            document_watcher: RefCell::new(None),
            documents_changed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            find_bar: find_search_bar.clone(),
            find_entry: find_entry.clone(),
            find_replace_row: replace_box.clone(),
            find_replace_entry: find_replace_entry.clone(),
            find_replace_one: find_replace_one.clone(),
            find_replace_all: find_replace_all.clone(),
            find_case: find_case.clone(),
            find_whole: find_whole.clone(),
            find_replace_toggle: find_replace_toggle.clone(),
            find_count,
            find_debounce: RefCell::new(None),
            windows: windows.clone(),
            untitled_counter: std::cell::Cell::new(0),
            recovery_dialog: RefCell::new(None),
            export_dialog: RefCell::new(None),
            export_bay,
            export_requests: RefCell::new(std::collections::HashMap::new()),
            export_request_seq: std::cell::Cell::new(0),
            command_requests: RefCell::new(std::collections::HashMap::new()),
            command_request_seq: std::cell::Cell::new(0),
            selection_export_requests: RefCell::new(std::collections::HashMap::new()),
            selection_export_seq: std::cell::Cell::new(0),
            mermaid_export_requests: RefCell::new(std::collections::HashMap::new()),
            mermaid_export_seq: std::cell::Cell::new(0),
            menu_actions: RefCell::new(std::collections::HashMap::new()),
            paste_requests: RefCell::new(std::collections::HashMap::new()),
            preferences_window: RefCell::new(None),
            preferences_page: std::cell::Cell::new(0),
            maintenance_source: RefCell::new(None),
            last_active_page: RefCell::new(None),
        });

        {
            let window = Rc::downgrade(&this);
            sidebar_for_handler.set_open_handler(move |path, query| {
                if let Some(window) = window.upgrade() {
                    window.open_workspace_document(path, query);
                }
            });
        }
        // 工作区右键命令分派(文件系统变更/剪贴板/刷新/关闭)。
        {
            let this_for_ctx = this.clone();
            sidebar_for_handler.set_context_command_handler(
                move |target: &crate::ui::sidebar::ContextTarget, action, relative| {
                    this_for_ctx.handle_workspace_context_command(target, action, relative);
                },
            );
        }
        let weak = Rc::downgrade(&this);
        sidebar_for_handler.set_import_handler(move |count, error| {
            if let Some(window) = weak.upgrade() {
                if let Some(error) = error {
                    window.set_status(&window.tr_fmt("导入失败：%@", &[&error]));
                } else if count > 0 {
                    window.set_status(&window.tr_fmt("已导入 %d 个文件", &[&count]));
                }
            }
        });
        // 树内拖拽移动:文件系统移动 + 已打开标签同步(path/标题/恢复快照)。
        {
            let this_for_move = this.clone();
            let root_for_move = this_for_move.workspace_root.clone();
            sidebar_for_handler.set_move_entry_handler(move |source_relative, target_dir| {
                let Some(root) = root_for_move.borrow().clone() else {
                    return;
                };
                let old_abs = root.join(source_relative);
                match crate::workspace::mutation::move_entry(&root, source_relative, target_dir) {
                    Ok(new_abs) => {
                        this_for_move.sidebar.set_workspace_root(Some(root.clone()));
                        this_for_move.sync_tabs_after_rename(&old_abs, &new_abs);
                        let status = if target_dir.is_empty() {
                            this_for_move.tr_text("已移动到工作区根")
                        } else {
                            this_for_move.tr_fmt("已移动到 %@", &[&target_dir])
                        };
                        this_for_move.set_status(&status);
                    }
                    Err(err) => this_for_move.set_status(&this_for_move.tr_fmt("移动失败：%@", &[&err.to_string()])),
                }
            });
        }
        // 大纲双击 → 跳转。源码模式以标题文本为锚(scrollToSourceHeading,
        // 对齐 macOS/Windows/Android 契约):可视化大纲的 position 是
        // ProseMirror 偏移,比源码字符偏移小,直接当源码位置用会固定落在
        // 标题上方。可视化模式走 scrollToPosition。
        {
            let this_for_outline = this.clone();
            sidebar_for_handler.set_outline_handler(move |position, text| {
                let Some(state) = this_for_outline.active_tab() else {
                    return;
                };
                let document_id = state.document.borrow().document_id.clone();
                let command = if state.source_mode.get() {
                    "scrollToSourceHeading"
                } else {
                    "scrollToPosition"
                };
                let text_payload = if state.source_mode.get() {
                    format!("{position}\t{text}")
                } else {
                    position.to_string()
                };
                state.webview.post_to_editor(&HostMessage::command_with_request(
                    &document_id,
                    0,
                    serde_json::json!({ "command": command, "text": text_payload }),
                    None,
                ));
            });
        }
        this.wire_find_bar(&find_entry, &find_next, &find_prev, &find_close);
        // 关闭请求:有未保存的修改时,先把恢复快照落盘(会话恢复靠它取回修改),再关。
        {
            let weak = Rc::downgrade(&this);
            this.window.connect_close_request(move |_| {
                match weak.upgrade() {
                    Some(window) => window.request_close(),
                    None => glib::Propagation::Proceed,
                }
            });
        }
        this.install_actions(app);
        this.wire_tab_view();
        this.wire_status_bar();
        this.install_command_action();
        this.guard_main_menu(menu_button);
        this.install_tab_menu();
        this.install_application_menu(app);
        // 按设置决定主菜单的形态:汉堡按钮,还是菜单栏。
        this.apply_menu_bar_form();
        this.apply_shortcuts(app);
        this.follow_dark_mode();
        let settings = this.settings.clone();
        this.window.connect_map(move |window| {
            if settings.borrow().top_most_window {
                super::topmost::set(window, true);
            }
        });
        this.refresh_status_bar_visibility();
        this.schedule_maintenance();
        // 每个窗口只维护一个轮询源，切换工作区时只替换监视器。
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            let Some(poller) = weak.upgrade() else { return glib::ControlFlow::Break };
            if poller.closing.get() { return glib::ControlFlow::Break; }
            if poller.needs_rescan.swap(false, std::sync::atomic::Ordering::Relaxed) {
                if let Some(root) = poller.workspace_root.borrow().clone() {
                    poller.sidebar.set_workspace_root(Some(root));
                }
            }
            poller.poll_external_changes();
            glib::ControlFlow::Continue
        });
        this
    }

    // ---- 对外(app 层)接口 ----

    pub fn widget(self: &Rc<Self>) -> &adw::ApplicationWindow {
        &self.window
    }

    /// 显示窗口(app 层调用)。
    pub fn present(self: &Rc<Self>) {
        self.window.present();
    }

    pub fn can_accept_tabs(self: &Rc<Self>) -> bool {
        !self.closing.get()
    }

    /// 注入本次运行的会话存档(见字段说明)。
    pub fn set_session_archive(self: &Rc<Self>, archive: Rc<crate::data::session::SessionArchive>) {
        *self.session_archive.borrow_mut() = Some(archive);
    }

    /// 留一句话,等接下来建的那个标签载入完成时显示在状态栏(见 startup_notice)。
    pub fn show_after_next_load(self: &Rc<Self>, text: String) {
        *self.startup_notice.borrow_mut() = Some(text);
    }

    /// 「退出」要关这扇窗口(对齐 macOS 的 terminateApplication):与点窗口的关闭按钮走
    /// 同一条确认——未保存的标签逐个问,取消就留着。结局交给 `observer`(true:关掉了;
    /// false:用户留下了它),只报一次。
    ///
    /// 窗口已经自己在关的路上时(用户先点了关闭按钮:确认框正开着,或者在等快照落盘),
    /// 这一次不重复发起——那一轮的结局会报给此刻设下的观察者。
    pub fn request_quit(self: &Rc<Self>) {
        if self.closing.get() {
            return;
        }
        if self.close_asking.get() || self.close_watchdog.borrow().is_some() {
            // 正在问或在等快照:留着那一轮,它结束时报结局。
            return;
        }
        self.window.close();
    }

    /// 接下来这扇窗口的关窗确认的结局(见 [`request_quit`](Self::request_quit))。要在
    /// `request_quit` 之前设:确认框弹出之前就可能有结局(没有未保存的标签,直接关)。
    pub fn set_close_observer(self: &Rc<Self>, observer: CloseObserver) {
        *self.close_observer.borrow_mut() = Some(observer);
    }

    /// 关窗请求。窗口里有未保存的修改时先逐个问「保存 / 不保存 / 取消」(对齐 macOS 的
    /// windowShouldClose:红绿灯关的是窗口本身,里面的标签先走保存确认),一次问一个;
    /// 点了取消就到此为止,窗口留着。全部处置完再关。
    ///
    /// 关窗时先收集阅读位置和仍需落盘的恢复快照。
    ///
    /// 真正要关的时候(`finish_close`):趁窗口和标签都还完好采下会话记录,移出窗口表。
    ///
    /// 等快照期间再点一次关闭(改完就关,看着没反应又点了一下):不重发请求,也不重挂
    /// 看门狗——否则先挂的那个到点时会再记一遍会话记录,同一个窗口在清单里出现两份,
    /// 下次启动开出两个一模一样的窗口。问着的时候再点也一样:不重复发问。
    fn request_close(self: &Rc<Self>) -> glib::Propagation {
        if self.closing.get() {
            return glib::Propagation::Proceed;
        }
        if self.close_watchdog.borrow().is_some() || self.close_asking.get() {
            return glib::Propagation::Stop;
        }
        // 上一次问到一半被取消时留下的「不保存」:修改照旧是未保存的,没有要丢的东西。
        self.close_discard_pending.borrow_mut().clear();
        if self.has_unsaved_tabs() {
            self.close_asking.set(true);
            self.ask_next_unsaved(Rc::new(Vec::new()));
            return glib::Propagation::Stop;
        }
        // 处置之后还有脏标签的话要等它们的快照落盘,这次关闭请求先拦下(见 close_now);
        // 回包到齐(或看门狗到点)时由那边自己把窗口关掉。
        if self.close_now() {
            glib::Propagation::Proceed
        } else {
            glib::Propagation::Stop
        }
    }

    /// 干净的文档也可能滚动过。关窗时更新已载入标签的阅读位置，只有脏标签写恢复文件。
    fn close_now(self: &Rc<Self>) -> bool {
        let archive = self.session_archive.borrow().is_some();
        let pending: Vec<_> = self.tab_states.borrow().iter().filter(|state| {
            let doc = state.document.borrow();
            doc.dirty || (archive && doc.path.is_some() && !state.startup_cover.is_visible())
        }).cloned().collect();
        if pending.is_empty() {
            self.finish_close();
            return true;
        }
        self.close_snapshots.set(pending.len());
        for state in &pending {
            // 回包在 handle_snapshot: requestId 是 CLOSE_SNAPSHOT_REQUEST,落盘并减计数。
            let document_id = state.document.borrow().document_id.clone();
            state.webview.post_to_editor(&HostMessage::request_snapshot(&document_id, 0, CLOSE_SNAPSHOT_REQUEST));
        }
        let weak = Rc::downgrade(self);
        let watchdog = glib::timeout_add_local(std::time::Duration::from_millis(CLOSE_SNAPSHOT_TIMEOUT_MS), move || {
            if let Some(window) = weak.upgrade() {
                window.close_watchdog.borrow_mut().take();
                log::warn!("[close] snapshot replies did not arrive in time; closing anyway");
                window.finish_close();
                window.window.close();
            }
            glib::ControlFlow::Break
        });
        *self.close_watchdog.borrow_mut() = Some(watchdog);
        false
    }

    /// 快照到齐(或看门狗到点):撤看门狗,记下会话记录,放行关闭。只会生效一次——
    /// 请求是 `close-request` 发的,窗口真关时 GTK 还会再发一次,那一次 `closing` 已经置位。
    fn finish_close(self: &Rc<Self>) {
        if self.closing.get() {
            return;
        }
        if let Some(watchdog) = self.close_watchdog.borrow_mut().take() {
            watchdog.remove();
        }
        self.close_snapshots.set(0);
        if let Some(archive) = self.session_archive.borrow().clone() {
            self.archive_window(&archive);
            self.windows.borrow_mut().retain(|other| !Rc::ptr_eq(other, self));
        }
        self.closing.set(true);
        self.sidebar.cancel_search();
        self.sidebar.cancel_scan();
        self.watcher.borrow_mut().take();
        self.document_watcher.borrow_mut().take();
        if let Some(timer) = self.maintenance_source.borrow_mut().take() {
            timer.remove();
        }
        if let Some(observer) = self.close_observer.borrow_mut().take() {
            observer(true);
        }
    }

    /// 窗口里有未保存的标签。
    fn has_unsaved_tabs(&self) -> bool {
        self.tab_states.borrow().iter().any(|state| state.document.borrow().dirty)
    }

    /// 第一个还没问过的未保存标签(关窗确认从第一个标签问起,按标签的次序)。
    fn next_unsaved_tab(&self, asked: &[Rc<TabState>]) -> Option<Rc<TabState>> {
        self.tab_states.borrow().iter().find(|state| state.document.borrow().dirty && !asked.iter().any(|seen| Rc::ptr_eq(seen, state))).cloned()
    }

    /// 关窗确认:逐个问未保存的标签,一次一个。没有要问的了就去关窗(见 close_after_prompts)。
    ///
    /// `asked` 是这一轮已经问过的:答了「保存」却没存成(取消了另存为、保存失败)的标签
    /// 仍是脏的,不记下来的话会绕回去再问一遍。
    fn ask_next_unsaved(self: &Rc<Self>, asked: Rc<Vec<Rc<TabState>>>) {
        let Some(state) = self.next_unsaved_tab(&asked) else {
            self.close_after_prompts();
            return;
        };
        let (dirty, has_file, writable) = {
            let document = state.document.borrow();
            (document.dirty, document.path.is_some(), !document.read_only.read_only)
        };
        let decision = super::disposition::decision_for_close(dirty, has_file, writable, self.settings.borrow().auto_save_enabled);
        if decision == super::disposition::Decision::AutoSave {
            // 自动保存的文档不问:保存成功后把它记进 asked,继续下一个;失败则中止关窗。
            let mut next_asked = asked.to_vec();
            next_asked.push(state.clone());
            let next_asked = Rc::new(next_asked);
            *self.close_save_next.borrow_mut() = Some(next_asked);
            self.save_tab(&state);
            return;
        }
        let name = self.tab_display_name(&state.document.borrow());
        let state_for_prompt = state.clone();
        self.ask_disposition(decision, &name, move |this, response| {
            this.close_prompt_answered(&state_for_prompt, response, &asked);
        });
    }

    /// 关窗确认里用户答了一个。
    fn close_prompt_answered(self: &Rc<Self>, state: &Rc<TabState>, response: &str, asked: &Rc<Vec<Rc<TabState>>>) {
        use super::disposition::Choice;
        let Some(choice) = super::disposition::choice_of(response) else { return };
        // 这一个问过了。
        let mut next_asked = asked.to_vec();
        next_asked.push(state.clone());
        let next_asked = Rc::new(next_asked);
        match choice {
            Choice::Discard => {
                // 先记下,不马上丢:后面还有标签,用户可能点取消。
                self.close_discard_pending.borrow_mut().push(state.clone());
                self.ask_next_unsaved(next_asked);
            }
            Choice::Cancel => self.close_prompts_cancelled(),
            Choice::Save => {
                // 保存;存成了接着问下一个,没存成(取消另存为、失败)就中止关窗——
                // 与 macOS 相同(saveExisting 失败即 cancel)。续做在 after_save_attempt。
                state.close_after_save.set(false);
                *self.close_save_next.borrow_mut() = Some(next_asked);
                // 看门狗由真正发出快照请求的 save_tab 挂:未命名文档先开另存为的选择框,
                // 选好落点之后才发请求,那时同样需要兜底。续做仍在 after_save_attempt。
                self.save_tab(state);
            }
        }
    }

    /// 这一轮全部问完:真的丢掉答了「不保存」的,然后关窗。
    fn close_after_prompts(self: &Rc<Self>) {
        self.close_asking.set(false);
        let pending = std::mem::take(&mut *self.close_discard_pending.borrow_mut());
        for state in &pending {
            self.discard_unsaved(state);
        }
        if self.close_now() {
            self.window.close();
        }
    }

    /// 用户点了取消(或者保存没存成):关窗中止,窗口留着。答了「不保存」的修改照旧是
    /// 未保存的——窗口都留着,不能就这么丢了。
    fn close_prompts_cancelled(self: &Rc<Self>) {
        self.close_asking.set(false);
        self.close_discard_pending.borrow_mut().clear();
        *self.close_save_next.borrow_mut() = None;
        if let Some(watchdog) = self.close_save_watchdog.borrow_mut().take() {
            watchdog.remove();
        }
        if let Some(observer) = self.close_observer.borrow_mut().take() {
            observer(false);
        }
    }

    /// 放弃一个标签的未保存修改:不再当作未保存,清掉它的恢复快照。
    fn discard_unsaved(self: &Rc<Self>, state: &Rc<TabState>) {
        self.discard_tab(state);
        self.update_tab_title(state);
    }

    fn persist_dirty_snapshot(&self, state: &TabState, markdown: String, revision: i64) {
        let document = state.document.borrow();
        // 已保存文档可能收到迟到的回包，此时不能重新生成未保存快照。
        if !document.dirty { return; }
        let entry = RecoveryEntry {
            save_format: Some(document.save_format()),
            document_id: state.recovery_id.clone(),
            path: document.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            markdown,
            revision: revision.to_string(),
            saved_at: glib::DateTime::now_utc().map(|d| d.to_unix()).unwrap_or(0),
            display_name: Some(self.tab_display_name(&document)),
        };
        if let Err(error) = save_recovery(&crate::app::recovery_dir(), &entry) {
            log::warn!("无法写入恢复快照: {error}");
        }
    }

    /// 关窗等的快照到了一个:落盘(与恢复快照同一个文件),到齐就关。
    fn note_close_snapshot(self: &Rc<Self>, state: &Rc<TabState>, markdown: String, revision: i64) {
        self.persist_dirty_snapshot(state, markdown, revision);
        // 仍可能在等别的标签的回包;到齐了就关。
        let left = self.close_snapshots.get().saturating_sub(1);
        self.close_snapshots.set(left);
        if left == 0 && self.close_watchdog.borrow().is_some() {
            self.finish_close();
            self.window.close();
        }
    }

    /// 会话恢复:选中指定序号的标签。
    pub fn select_tab(self: &Rc<Self>, index: usize) {
        let view = self.tabs.borrow();
        let pages = view.n_pages();
        if pages == 0 {
            return;
        }
        let page = view.nth_page((index.min(pages as usize - 1)) as i32);
        view.set_selected_page(&page);
    }

    /// 恢复一个窗口的会话:几何、工作区、已关闭的标签,然后是各个标签。
    ///
    /// 要在窗口显示(present)之前调用——几何要赶在窗口第一次排版前设下。
    /// 标签的读取(磁盘上的文件、恢复快照)放线程池;全部读回来之后按清单里的顺序建
    /// 标签,再选中活动标签(标签一个都没有时选中会让 libadwaita 断言崩溃)。
    pub fn restore_session(self: &Rc<Self>, session: &crate::data::session::SessionWindow) {
        self.apply_session_geometry(session);
        // 工作区:侧栏扫描 + 监视。目录不在了就当没有工作区。
        if let Some(root) = session.workspace_path.as_deref().map(PathBuf::from) {
            if root.is_dir() {
                self.sidebar.set_workspace_root(Some(root.clone()));
                self.start_workspace_watcher(&root);
            } else {
                log::info!("[session] workspace {} is gone; restored without it", root.display());
            }
        }
        *self.closed_tabs.borrow_mut() = session.closed_tabs.clone();
        if let Some(width) = session.sidebar_width {
            let width = sidebar_width_for_window(width, self.sidebar.min_width(), self.window.default_size().0);
            self.sidebar_width_memory.set(width);
            if session.sidebar_visible {
                self.paned.set_position(width);
            }
        }
        match session.sidebar_tab.as_deref() {
            Some("outline") => self.sidebar.show_page(super::sidebar::SidebarPage::Outline),
            Some("workspace") => self.sidebar.show_page(super::sidebar::SidebarPage::Workspace),
            _ => {}
        }
        if let Some(width) = session.outline_width {
            self.outline_width.set(width);
        }
        self.set_outline_detached(session.outline_detached);
        if let Some(visible) = session.status_bar_visible {
            self.status_bar.set_visible(visible);
        }
        // 侧栏上次是收着的:不动画,直接收起(见 animate_sidebar_toggle)。
        if !session.sidebar_visible {
            self.paned.set_shrink_start_child(true);
            self.paned.set_position(0);
        }
        // 最大化要等窗口显示出来之后(见 app 层:present 之后调 maximize_if_needed)。
        self.restore_maximized.set(session.maximized);

        let records: Vec<crate::data::session::SessionTab> = session.tabs.clone();
        if records.is_empty() {
            return;
        }
        let ids = Rc::new(records.iter().filter_map(|tab| tab.document_id.clone()).collect::<Vec<_>>());
        self.loading_recoveries.borrow_mut().extend(ids.iter().cloned());
        self.restore_waiters.replace(Some(Vec::new()));
        let active = session.active_tab;
        let pending: Rc<RefCell<Vec<Option<LoadedTab>>>> = Rc::new(RefCell::new(vec![None; records.len()]));
        let remaining = Rc::new(std::cell::Cell::new(records.len()));
        for (index, record) in records.into_iter().enumerate() {
            let ids = ids.clone();
            let this = self.clone();
            let pending = pending.clone();
            let remaining_cell = remaining.clone();
            glib::spawn_future_local(async move {
                let loaded = gio::spawn_blocking(move || load_session_tab(&record)).await.ok().flatten();
                pending.borrow_mut()[index] = loaded;
                // 全部读回来(或确认读不到)才建标签:按清单里的顺序,读得快慢不影响。
                if remaining_cell.get() == 1 {
                    let loaded = std::mem::take(&mut *pending.borrow_mut());
                    for tab in ids.iter() {
                        this.loading_recoveries.borrow_mut().remove(tab);
                    }
                    if this.can_accept_tabs() {
                        this.create_restored_tabs(loaded, active);
                    }
                    for waiter in this.restore_waiters.take().unwrap_or_default() {
                        let _ = waiter.send(());
                    }
                } else {
                    remaining_cell.set(remaining_cell.get() - 1);
                }
            });
        }
    }

    /// 窗口显示之后调用:上次是最大化的,现在最大化(Xvfb 下没有窗口管理器,
    /// 请求会被忽略,真机才生效)。
    pub fn restore_maximized_if_needed(self: &Rc<Self>) {
        if let (Some(origin), Some(surface)) = (self.restore_origin.take(), self.window.surface()) {
            super::topmost::origin(&surface, Some(origin));
        }
        if self.restore_maximized.replace(false) {
            self.window.maximize();
        }
    }

    /// 会话里的几何:窗口尺寸(没记或太小就用默认的,大过屏幕就收到屏幕大小)。
    /// 最大化不在这里——要等窗口显示出来,见 restore_maximized_if_needed。
    fn apply_session_geometry(&self, session: &crate::data::session::SessionWindow) {
        let ((width, height), origin) = super::placement::restore(
            &gtk::prelude::WidgetExt::display(&self.window), session,
            (DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT),
        );
        self.restore_origin.set(origin);
        self.window.set_default_size(width, height);
    }

    /// 会话和手动恢复共用最后一次路径检查。读盘期间其他窗口也可能打开原件。
    fn create_restored_tab(self: &Rc<Self>, mut tab: LoadedTab) -> adw::TabPage {
        let conflict = tab.recovered_markdown.is_some()
            && tab.path.as_deref().is_some_and(|path| self.has_open_document(path));
        if conflict {
            let path = tab.path.take().expect("conflicting document has a path");
            let format = tab.restore.save_format.get_or_insert_with(|| {
                let detection = detect(&tab.snapshot.bytes);
                crate::data::recovery::SaveFormat::capture(
                    EncodingDecision::from_detection(&detection),
                    &detect_newline(&detection.decoded),
                    document_type_for(&path) == "plainText",
                )
            });
            tab.restore.detached_plain_text = format.plain_text;
            tab.snapshot = DocumentSnapshot::default();
        }
        let page = self.create_tab_inner(tab.path, tab.snapshot, tab.recovered_markdown, "markdown", tab.read_only, Some(tab.restore));
        if conflict {
            if let Some(state) = self.tab_state_of(&page) {
                if let Some(markdown) = state.document.borrow().recovered_markdown.clone() {
                    self.persist_dirty_snapshot(&state, markdown, 0);
                }
                *state.status_after_load.borrow_mut() = Some(self.tr_text("原文件已打开，草稿已恢复为副本"));
            }
        }
        page
    }

    /// 按清单里的顺序建出恢复的标签,然后选中活动标签。
    ///
    /// 活动标签读不到(文件没了)时选中建出来的第一个。全部建完才选:标签一个都没有的
    /// 时候选中会让 libadwaita 断言崩溃。
    fn create_restored_tabs(self: &Rc<Self>, loaded: Vec<Option<LoadedTab>>, active: usize) {
        let mut first_page: Option<adw::TabPage> = None;
        let mut active_page: Option<adw::TabPage> = None;
        for (index, tab) in loaded.into_iter().enumerate() {
            let Some(tab) = tab else { continue };
            let page = self.create_restored_tab(tab);
            first_page.get_or_insert_with(|| page.clone());
            if index == active {
                active_page = Some(page);
            }
        }
        if let Some(page) = active_page.or(first_page) {
            self.tabs.borrow().set_selected_page(&page);
            // 只定位最终的活动文档，恢复各个标签时不强制切回工作区。
            if let Some(path) = self.active_tab().and_then(|tab| tab.document.borrow().path.clone()) {
                self.sidebar.select_workspace_path(&path);
            }
        }
    }

    /// 根窗口(对话框 transient 用)。
    pub fn gtk_window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    pub(super) fn settings_dialog_parent(&self) -> gtk::Window {
        self.preferences_window.borrow().as_ref().and_then(glib::WeakRef::upgrade)
            .filter(gtk::prelude::WidgetExt::is_visible)
            .map(gtk::prelude::Cast::upcast)
            .unwrap_or_else(|| self.window.clone().upcast())
    }

    /// 界面语言(对话框文案查表用)。
    pub(crate) fn language(&self) -> String {
        self.lang.borrow().clone()
    }

    /// 界面语言的副本(内部各处构造文案用)。
    fn lang(&self) -> String {
        self.lang.borrow().clone()
    }

    /// 打开或聚焦五页偏好窗口。语言切换时旧窗口关闭,再从同一页重建。
    pub fn show_preferences(self: &Rc<Self>, page: usize) {
        let existing = self.preferences_window.borrow().as_ref().and_then(glib::WeakRef::upgrade);
        if let Some(existing) = existing {
            // 关掉的窗口对象可能还没回收:不可见就不再拿出来 present,直接新建。
            if existing.is_visible() {
                existing.present();
                return;
            }
            *self.preferences_window.borrow_mut() = None;
        }
        let window = super::preferences::show(self.clone(), page);
        *self.preferences_window.borrow_mut() = Some(window.downgrade());
    }

    /// 偏好窗口关闭后清掉弱引用;再次打开新建。
    pub fn preferences_closed(&self, window: &adw::PreferencesWindow) {
        let same = self.preferences_window.borrow().as_ref().and_then(glib::WeakRef::upgrade).is_some_and(|open| open == *window);
        if same {
            *self.preferences_window.borrow_mut() = None;
        }
    }

    pub(crate) fn set_preferences_page(&self, index: usize) {
        self.preferences_page.set(index);
    }

    /// 一份设置被所有窗口共享:任何一扇里的偏好变更都应用到每一扇。
    /// 语言变化时重建菜单、侧栏、状态栏与偏好窗口;编辑器设置与主题直接重发。
    pub fn apply_preferences_to_all(self: &Rc<Self>) {
        let windows = self.windows.borrow().clone();
        for window in &windows {
            window.apply_preferences();
        }
    }

    fn apply_preferences(self: &Rc<Self>) {
        self.refresh_tab_mode();
        let old_language = self.lang();
        let new_language = crate::l10n::resolve_language(&self.settings.borrow().display_language);
        let language_changed = new_language != old_language;
        if language_changed {
            *self.lang.borrow_mut() = new_language;
        }
        // 语言切换要留在用户正看的那一页:以打开着的窗口为准,没开就用记住的页。
        let page = self
            .preferences_window
            .borrow()
            .as_ref()
            .and_then(glib::WeakRef::upgrade)
            .filter(gtk::prelude::WidgetExt::is_visible)
            .and_then(|window| window.visible_page())
            .and_then(|page| page.name().map(|name| name.to_string()))
            .and_then(|name| ["file", "editor", "appearance", "general", "images"].iter().position(|candidate| *candidate == name))
            .unwrap_or_else(|| self.preferences_page.get());
        self.set_preferences_page(page);
        let current_language = self.lang();
        crate::l10n::set_language(&current_language);
        if language_changed {
            self.menu_bar_loaded.set(false);
        }
        self.apply_menu_bar_form();
        self.refresh_menu_actions();
        self.refresh_status_bar_visibility();
        self.refresh_selected_tab_ui();
        super::topmost::set(&self.window, self.settings.borrow().top_most_window);
        self.apply_editor_settings();
        self.reapply_styles();
        self.restart_maintenance();
        for state in self.tab_states.borrow().iter() {
            state.webview.set_ctrl_wheel_zoom(self.settings.borrow().ctrl_wheel_zoom);
            self.update_tab_title(state);
        }
        if language_changed {
            self.sidebar.apply_language(&current_language);
            let new_tab_label = self.tr_text("新建标签");
            self.new_tab_button.set_tooltip_text(Some(&new_tab_label));
            self.new_tab_button.update_property(&[gtk::accessible::Property::Label(&new_tab_label)]);
            let all_tabs_label = self.tr_text("所有标签");
            self.all_tabs_button.set_tooltip_text(Some(&all_tabs_label));
            self.all_tabs_button.update_property(&[gtk::accessible::Property::Label(&all_tabs_label)]);
            self.rebuild_menu_bar();
            // close() may synchronously call preferences_closed(), which borrows the same cell.
            let previous = self.preferences_window.borrow_mut().take().and_then(|weak| weak.upgrade());
            let Some(window) = previous.filter(gtk::prelude::WidgetExt::is_visible) else { return };
            window.close();
            let this = self.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
                this.show_preferences(page);
            });
        }
    }

    /// 菜单栏只在加载时搭一次骨架;语言变化后重建一次,之后仍按弹出时换子菜单。
    fn rebuild_menu_bar(self: &Rc<Self>) {
        if self.settings.borrow().menu_bar_visible {
            let model = self.fresh_main_menu();
            self.menu_bar.set_menu_model(Some(&model));
        }
    }

    fn restart_maintenance(self: &Rc<Self>) {
        if let Some(source) = self.maintenance_source.borrow_mut().take() {
            source.remove();
        }
        self.schedule_maintenance();
    }

    /// 按设置的间隔巡检所有脏标签。自动保存只针对已有文件、可写、非只读的文档;
    /// 其余标签保留 3 秒崩溃恢复防抖,巡检时再补一份最新快照。
    fn schedule_maintenance(self: &Rc<Self>) {
        let this = self.clone();
        let seconds = self.settings.borrow().snapshot_interval_seconds.max(1) as u64;
        let source = glib::timeout_add_local(std::time::Duration::from_secs(seconds), move || {
            let states = this.tab_states.borrow().iter().cloned().collect::<Vec<_>>();
            for state in states {
                this.maintain_tab(&state);
            }
            glib::ControlFlow::Continue
        });
        *self.maintenance_source.borrow_mut() = Some(source);
    }

    fn maintain_tab(self: &Rc<Self>, state: &Rc<TabState>) {
        let (dirty, has_file, writable, pending) = {
            let document = state.document.borrow();
            (document.dirty, document.path.is_some(), !document.read_only.read_only, document.pending_save)
        };
        if !dirty || pending {
            return;
        }
        if has_file && writable && self.settings.borrow().auto_save_enabled {
            self.save_tab(state);
        } else {
            self.write_recovery_snapshot(state);
        }
    }

    /// 切换活动标签:保存离开的脏文档(按设置),未命名文档先补快照。切换本身不阻塞,
    /// 与 macOS 的 performTabSwitchSave 相同;保存失败由既有保存闭环报告。
    fn save_before_tab_switch(self: &Rc<Self>, page: &adw::TabPage) {
        let Some(previous) = self.last_active_page.borrow_mut().replace(page.clone()) else { return };
        if previous == *page {
            return;
        }
        let Some(state) = self.tab_states.borrow().iter().find(|state| state.page == previous).cloned() else { return };
        if self.find_bar.is_search_mode() {
            // 清除旧页的高亮，不调用会抢回编辑器焦点的 findClose。
            self.send_command(&state, "findText", "");
            self.find_count.set_text("");
        }
        let (dirty, has_file, pending) = {
            let document = state.document.borrow();
            (document.dirty, document.path.is_some(), document.pending_save)
        };
        if !dirty || pending {
            return;
        }
        match super::disposition::tab_switch_action(dirty, has_file, self.settings.borrow().save_on_document_switch) {
            super::disposition::TabSwitchAction::Save => self.save_tab(&state),
            super::disposition::TabSwitchAction::SnapshotOnly => {
                self.write_recovery_snapshot(&state);
            }
            super::disposition::TabSwitchAction::Nothing => {}
        }
    }

    /// 恢复列表不应列出或清理任一窗口正在使用的备份，包括读盘中的标签。
    pub(crate) fn recovery_in_use(&self, id: &str) -> bool {
        let owns = |window: &Self| {
            window.loading_recoveries.borrow().contains(id)
                || window.tab_states.borrow().iter().any(|state| {
                    state.recovery_id == id
                })
        };
        owns(self) || self.windows.borrow().iter().any(|window| owns(window))
    }

    /// 写入恢复内容或另存为前，检查所有窗口，包括软链接和硬链接。
    pub(super) fn has_open_document(&self, path: &Path) -> bool {
        let owns = |window: &Self| window.tab_states.borrow().iter().any(|state| {
            state.document.borrow().path.as_deref()
                .is_some_and(|other| crate::documents::conflict::same_file(other, path))
        });
        owns(self) || self.windows.borrow().iter().any(|window| owns(window))
    }

    /// 恢复对话框槽位(ui::recovery_dialog 读写)。
    pub(crate) fn recovery_dialog_slot(
        &self,
    ) -> &RefCell<Option<gtk::glib::WeakRef<gtk::Dialog>>> {
        &self.recovery_dialog
    }

    /// 导出窗口槽位(ui::export_dialog 读写)。
    pub(crate) fn export_dialog_slot(&self) -> &RefCell<Option<Rc<export_dialog::Dialog>>> {
        &self.export_dialog
    }

    /// 已打开的导出窗口(自动化验证用)。
    pub fn export_dialog_window(&self) -> Option<adw::Window> {
        self.export_dialog.borrow().as_ref().map(|dialog| dialog.window.clone())
    }

    pub(crate) fn export_bay(&self) -> Rc<RenderBay> {
        self.export_bay.clone()
    }

    pub(crate) fn settings(&self) -> Rc<RefCell<AppSettings>> {
        self.settings.clone()
    }

    /// 活动标签的导出来源:文档 id、显示名、路径与内核通道。
    pub(crate) fn active_export_source(self: &Rc<Self>) -> Option<ExportSource> {
        let state = self.active_tab()?;
        let (document_id, display_name, path) = {
            let document = state.document.borrow();
            (document.document_id.clone(), self.tab_display_name(&document), document.path.clone())
        };
        Some(ExportSource {
            document_id,
            display_name,
            path,
            webview: state.webview.clone(),
            context: state.webview.widget().web_context()?,
        })
    }

    /// 编辑器当前应使用的配色主题 id。
    pub(crate) fn current_theme_id(&self) -> Option<String> {
        let settings = self.settings.borrow();
        let dark = adw::StyleManager::default().is_dark();
        crate::export::styles::resolve_theme_id(
            &crate::export::styles::global(),
            settings.follow_system_theme,
            dark,
            &settings.color_theme,
            &settings.default_light_theme_id,
            &settings.default_dark_theme_id,
        )
    }

    /// 向活动标签的内核请求导出 HTML(exportDocument);回包在 ExportContent 分支按
    /// requestId 路由到这里登记的回调。30 s 没有回包按超时处理(内核载荷非法时不回包)。
    pub(crate) fn request_export_html(
        self: &Rc<Self>,
        payload: &str,
        done: ExportHtmlCallback,
    ) {
        let Some(source) = self.active_export_source() else {
            return done(Err(tr_text(&self.language(), "没有可导出的文档")));
        };
        let request_id = format!("export-{}", self.export_request_seq.get() + 1);
        self.export_request_seq.set(self.export_request_seq.get() + 1);
        self.export_requests.borrow_mut().insert(request_id.clone(), done);
        source.webview.post_to_editor(&HostMessage::command_with_request(
            &source.document_id,
            0,
            serde_json::json!({ "command": "exportDocument", "text": payload }),
            Some(&request_id),
        ));
        let this = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(30), move || {
            if let Some(done) = this.export_requests.borrow_mut().remove(&request_id) {
                done(Err(tr_text(&this.language(), "导出超时")));
            }
        });
    }

    pub(crate) fn archive_window(self: &Rc<Self>, archive: &crate::data::session::SessionArchive) {
        use crate::data::help_documents::{changelog_only_window, versioned_copies_root};

        let record = self.session_record();
        if !changelog_only_window(&record, &versioned_copies_root().join("changelog")) {
            archive.record(record);
        }
    }

    /// 窗口的会话记录(退出时写进会话清单,下次启动据此恢复):几何、工作区、
    /// 每个标签的状态与阅读位置、已关闭的标签。
    pub fn session_record(self: &Rc<Self>) -> crate::data::session::SessionWindow {
        // GTK 持续维护普通窗口的尺寸，最大化或全屏时仍可读回还原尺寸。
        // 直接量 widget 会取到屏幕大小，首次最大化启动时也没有普通布局可采样。
        let (width, height) = self.window.default_size();
        let (width, height) = crate::data::session::size_to_remember(width, height, false, false)
            .or_else(|| crate::data::session::size_to_remember(
                self.window.width(), self.window.height(), self.window.is_maximized(), self.window.is_fullscreen(),
            ))
            .unwrap_or((DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT));
        let tabs: Vec<crate::data::session::SessionTab> = self
            .tab_states
            .borrow()
            .iter()
            .map(|state| {
                let document = state.document.borrow();
                let mut tab = crate::data::session::SessionTab {
                    save_format: (document.path.is_none() || document.dirty).then(|| document.save_format()),
                    path: document.path.as_ref().map(|path| path.to_string_lossy().into_owned()),
                    title: self.tab_display_name(&document),
                    untitled_sequence: document.untitled_sequence,
                    detached_file_extension: (document.path.is_none() && document.document_type == "plainText").then(|| "txt".into()),
                    dirty: document.dirty,
                    // 脏文档的正文在恢复快照里,按这个 id 找。干净的文档从磁盘重读。
                    document_id: document.dirty.then(|| state.recovery_id.clone()),
                    source_mode: state.source_mode.get(),
                    read_only: document.read_only.read_only,
                    read_only_locked: document.read_only.locked,
                    ..Default::default()
                };
                drop(document);
                state.viewport.borrow().write_to(&mut tab);
                tab
            })
            .collect();
        // 最简模式只是暂时隐藏；动画期间按目标状态保存，避免留下中间帧。
        let (sidebar_visible, status_visible) = if self.minimal_mode.get() {
            self.minimal_restore.get()
        } else {
            (self.sidebar_animation.borrow().as_ref().map_or_else(
                || self.paned.position() > 0, |animation| animation.opening,
            ), self.status_bar.is_visible())
        };
        let (monitor_connector, monitor_offset) = super::placement::capture(&self.window);
        crate::data::session::SessionWindow {
            monitor_connector,
            monitor_offset,
            width,
            height,
            maximized: self.window.is_maximized(),
            workspace_path: self
                .workspace_root
                .borrow()
                .as_ref()
                .map(|root| root.to_string_lossy().into_owned()),
            sidebar_visible,
            sidebar_width: Some(self.sidebar_width_memory.get()),
            outline_detached: self.sidebar.outline_detached(),
            outline_width: Some(self.current_outline_width()),
            sidebar_tab: Some(match self.sidebar.current_page() {
                super::sidebar::SidebarPage::Workspace => "workspace",
                super::sidebar::SidebarPage::Outline => "outline",
            }.into()),
            status_bar_visible: Some(status_visible),
            active_tab: self.active_tab_index(),
            tabs,
            closed_tabs: self.closed_tabs.borrow().iter().filter(|r| r.path.is_some()).cloned().collect(),
        }
    }

    /// 直接打开一个文件夹作为工作区(启动选项「恢复最后工作区」、会话恢复之外的路)。
    /// 与文件夹对话框走同一条:侧栏扫描 + 监视 + 记最近文件夹。目录不在了就什么都不做。
    pub fn open_workspace(self: &Rc<Self>, root: &Path) {
        if !root.is_dir() {
            return;
        }
        self.sidebar.set_workspace_root(Some(root.to_path_buf()));
        self.start_workspace_watcher(root);
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        let mut settings = self.settings.borrow_mut();
        if settings.record_recent_folders {
            settings.remember_recent_folder(&root.to_string_lossy(), &name);
            crate::app::persist_settings(&settings);
        }
    }

    /// 当前工作区的根(没开工作区时为 None)。
    pub fn workspace_path(&self) -> Option<PathBuf> {
        self.workspace_root.borrow().clone()
    }

    /// 「已关闭的标签」有几条。
    pub fn closed_tab_count(&self) -> usize {
        self.closed_tabs.borrow().len()
    }

    /// 侧栏是不是收着的。
    pub fn sidebar_is_collapsed(&self) -> bool {
        self.paned.position() == 0
    }

    pub fn tab_paths(self: &Rc<Self>) -> Vec<String> {
        self.tab_states
            .borrow()
            .iter()
            .filter_map(|state| state.document.borrow().path.as_ref().map(|p| p.to_string_lossy().into_owned()))
            .collect()
    }

    pub fn active_tab_index(self: &Rc<Self>) -> usize {
        let view = self.tabs.borrow();
        let Some(selected) = view.selected_page() else {
            return 0;
        };
        for index in 0..view.n_pages() {
            if view.nth_page(index) == selected {
                return index as usize;
            }
        }
        0
    }

    pub fn open_document_in_tab(self: &Rc<Self>, path: &Path) {
        self.enqueue_open(path, TabOpenRequest::Normal);
    }

    pub fn open_external_documents(self: &Rc<Self>, paths: &[PathBuf]) {
        let mode = self.settings.borrow().external_file_open_mode;
        for (index, path) in paths.iter().enumerate() {
            self.enqueue_open(path, TabOpenRequest::External(mode.for_event(index)));
        }
    }

    fn open_preferred_document(self: &Rc<Self>, path: &Path) {
        let request = match self.settings.borrow().external_file_open_mode {
            ExternalFileOpenMode::CurrentWindow => TabOpenRequest::Replace,
            _ => TabOpenRequest::Normal,
        };
        self.enqueue_open(path, request);
    }

    fn open_workspace_document(self: &Rc<Self>, path: &Path, query: Option<String>) {
        self.enqueue_open(path, TabOpenRequest::Workspace { query });
    }

    // 同一窗口按用户选择的顺序创建标签。后续请求可以复用前一次刚建好的标签。
    fn enqueue_open(self: &Rc<Self>, path: &Path, request: TabOpenRequest) {
        self.queue_open(PendingOpen::File(path.to_owned(), request));
    }

    fn queue_open(self: &Rc<Self>, pending: PendingOpen) {
        if !self.can_accept_tabs() { return; }
        self.pending_opens.borrow_mut().push_back(pending);
        if self.opening.replace(true) { return; }
        let this = self.clone();
        glib::spawn_future_local(async move {
            while this.can_accept_tabs() {
                let next = this.pending_opens.borrow_mut().pop_front();
                match next {
                    Some(PendingOpen::File(path, request)) => this.open_one(path, request).await,
                    Some(PendingOpen::Reopen) => {
                        // 连按快捷键时，等前一次完成再取栈顶。失败或取消不能丢记录。
                        let next = this.closed_tabs.borrow().last().cloned();
                        if let Some(record) = next {
                            if let Some(path) = &record.path {
                                this.open_one(PathBuf::from(path), TabOpenRequest::Restore(Box::new(record))).await;
                            } else {
                                this.reopen_draft(record).await;
                            }
                        } else {
                            this.set_status(&this.tr_text("没有可重新打开的标签"));
                        }
                    }
                    None => break,
                }
            }
            this.opening.set(false);
        });
    }

    fn open_targets(self: &Rc<Self>, request: &TabOpenRequest) -> Vec<Rc<Self>> {
        let mut targets = vec![self.clone()];
        if matches!(request, TabOpenRequest::External(_)) {
            targets.extend(self.windows.borrow().iter()
                .filter(|w| !Rc::ptr_eq(w, self) && w.can_accept_tabs()).cloned());
        }
        targets
    }

    fn activate_open_tab(self: &Rc<Self>, path: &Path, request: &TabOpenRequest) -> bool {
        for window in self.open_targets(request) {
            let existing = window.tab_states.borrow().iter()
                .find(|state| state.document.borrow().path.as_deref() == Some(path)).cloned();
            let Some(state) = existing else { continue };
            window.tabs.borrow().set_selected_page(&state.page);
            match request {
                TabOpenRequest::Restore(record) => self.consume_closed_tab(record),
                TabOpenRequest::ReadOnly => window.confirm_open_read_only(state),
                TabOpenRequest::Workspace { query: Some(query) } => {
                    if state.startup_cover.is_visible() {
                        state.workspace_query.replace(Some(query.clone()));
                    } else {
                        window.find_workspace_query(query);
                    }
                }
                TabOpenRequest::External(_) => window.present(),
                _ => {}
            }
            return true;
        }
        false
    }

    async fn open_one(self: &Rc<Self>, path: PathBuf, request: TabOpenRequest) {
        // 外部请求跨窗口去重，不能只等当前窗口。等待期间不持有 GTK 或设置的借用。
        for window in self.open_targets(&request) {
            let ready = window.restore_waiters.borrow_mut().as_mut().map(|waiters| {
                let (sender, receiver) = futures_channel::oneshot::channel();
                waiters.push(sender);
                receiver
            });
            if let Some(ready) = ready { let _ = ready.await; }
        }
        if !self.can_accept_tabs() || self.activate_open_tab(&path, &request) { return; }
        let replace = {
            let settings = self.settings.borrow();
            match request {
                TabOpenRequest::External(mode) => mode == ExternalFileOpenMode::CurrentWindow,
                TabOpenRequest::Workspace { .. } => !settings.multi_tab_enabled || !settings.workspace_open_in_new_tab,
                TabOpenRequest::Replace => true,
                _ => !settings.multi_tab_enabled,
            }
        };
        let original = replace.then(|| self.active_tab()).flatten();
        let candidates: Vec<PathBuf> = self.open_targets(&request).iter()
            .flat_map(|w| w.tab_states.borrow().iter()
                .filter_map(|s| s.document.borrow().path.clone()).collect::<Vec<_>>())
            .collect();
        let source = path.clone();
        let result = gio::spawn_blocking(move || {
            // 与另存为、只读保护共用文件身份判断，软链接和硬链接均复用原标签。
            if let Some(alias) = candidates.into_iter().find(|p| crate::documents::conflict::same_file(&source, p)) {
                return OpenedDocument::Alias(alias);
            }
            OpenedDocument::Read(read_document(&source))
        }).await;
        if !self.can_accept_tabs() || self.activate_open_tab(&path, &request) { return; }
        match result {
            Ok(OpenedDocument::Alias(alias)) => {
                if !self.activate_open_tab(&alias, &request) {
                    // 解析期间原标签已关闭或另存为，重新按当前状态处理本次打开。
                    self.pending_opens.borrow_mut().push_front(PendingOpen::File(path, request));
                }
            }
            Ok(OpenedDocument::Read(Ok(snapshot))) => {
                let target = if matches!(request, TabOpenRequest::External(ExternalFileOpenMode::NewWindow))
                    && self.tabs.borrow().n_pages() > 0 {
                    let Some(window) = self.create_window() else { return };
                    window
                } else {
                    self.clone()
                };
                let mut position = None;
                // 正在保存或已离开的标签不能替换，仍在新标签中完成打开请求。
                if let Some(state) = original.filter(|state| self.tab_is_open(state)
                    && state.page.is_selected() && !state.close_after_save.get() && !state.document.borrow().pending_save) {
                    let Some(index) = self.close_for_replacement(&state).await else { return };
                    position = Some(index);
                    if self.activate_open_tab(&path, &request) { return; }
                }
                let path_str = path.to_string_lossy();
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                {
                    let mut settings = self.settings.borrow_mut();
                    settings.remember_recent_file(&path_str, &name);
                    crate::app::persist_settings(&settings);
                }
                let page = match &request {
                    TabOpenRequest::Restore(record) => {
                        let restore = Self::closed_viewport(record);
                        let page = target.create_tab_inner(Some(path), snapshot, None, "markdown", record.read_only, Some(restore));
                        self.consume_closed_tab(record);
                        page
                    }
                    TabOpenRequest::ReadOnly => target.create_read_only_tab_with_snapshot(path, snapshot),
                    _ => target.create_tab_with_snapshot(path, snapshot, None),
                };
                target.restore_tab_position(&page, position);
                target.tabs.borrow().set_selected_page(&page);
                if matches!(request, TabOpenRequest::External(_)) { target.present(); }
                if let TabOpenRequest::Workspace { query: Some(query) } = request {
                    if let Some(state) = self.tab_states.borrow().iter().find(|state| state.page == page) {
                        state.workspace_query.replace(Some(query));
                    }
                }
            }
            Ok(OpenedDocument::Read(Err(err))) => {
                log::warn!("[window] 无法读取 {}: {err}", path.display());
                self.set_status(&self.tr_fmt("无法读取 %@：%@", &[&path.display(), &err]));
            }
            Err(_) => self.set_status(&self.tr_fmt("无法读取 %@", &[&path.display()])),
        }
    }

    /// 内置文档通过状态目录中的副本打开,会话可恢复,练习也能正常保存。
    fn open_help_document(
        self: &Rc<Self>,
        document: crate::data::help_documents::HelpDocument,
        new_window: bool,
    ) -> bool {
        let relative = document.relative_path(&self.lang());
        let copies = if document.read_only() {
            crate::data::help_documents::versioned_copies_root()
        } else {
            crate::data::help_documents::copies_root()
        };
        let path = copies.join(&relative);
        // 先在所有窗口中查找,避免再次打开时污染正在编辑的练习副本。
        for window in self.windows.borrow().iter() {
            let tab = window.tab_states.borrow().iter().find(|state| {
                state.document.borrow().path.as_deref() == Some(path.as_path())
            }).cloned();
            if let Some(tab) = tab {
                window.tabs.borrow().set_selected_page(&tab.page);
                window.present();
                return true;
            }
        }

        let source = crate::app::editor_resources_root().with_file_name("help").join(relative);
        let load = || -> Result<DocumentSnapshot, WriteError> {
            if document.read_only() || !path.is_file() {
                let bytes = std::fs::read(&source).map_err(WriteError::Io)?;
                std::fs::create_dir_all(path.parent().expect("help document has a parent"))
                    .map_err(WriteError::Io)?;
                write_document_as(&path, &bytes)?;
            }
            read_document(&path).map_err(WriteError::Io)
        };
        let snapshot = match load() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                log::warn!("[help] could not open {}: {error}", source.display());
                self.set_status(&self.tr_text(document.error_key()));
                return false;
            }
        };
        let window = if new_window || (!self.settings.borrow().multi_tab_enabled && self.active_tab().is_some()) {
            let Some(window) = self.create_window() else { return false; };
            window
        } else {
            self.clone()
        };
        let page = if document.read_only() {
            window.create_read_only_tab_with_snapshot(path, snapshot)
        } else {
            window.create_tab_with_snapshot(path, snapshot, None)
        };
        window.tabs.borrow().set_selected_page(&page);
        true
    }

    pub(crate) fn present_startup_changelog(self: &Rc<Self>, settings_existed: bool) {
        use crate::data::help_documents::{changelog_on_launch, version_order, HelpDocument};

        let current = env!("CARGO_PKG_VERSION");
        let previous = self.settings.borrow().last_changelog_shown_version.clone();
        if previous.as_deref().and_then(|last| version_order(current, last))
            .is_some_and(|order| order.is_le())
        {
            return;
        }
        // Open in its own window so asynchronous session restore and external
        // file opens can finish with their original active tab.
        if changelog_on_launch(current, previous.as_deref(), settings_existed)
            && !self.open_help_document(HelpDocument::Changelog, true)
        {
            return;
        }
        let mut settings = self.settings.borrow_mut();
        settings.last_changelog_shown_version = Some(current.into());
        crate::app::persist_settings(&settings);
    }

    /// 以恢复内容打开:文件存在则以恢复 markdown 载入并置脏(保留快照至下次保存)。
    pub fn open_document_recovered(self: &Rc<Self>, path: Option<&Path>, markdown: String) {
        self.open_recovery_buffer(path, markdown, None, None);
    }

    pub(super) fn open_recovery_buffer(
        self: &Rc<Self>, path: Option<&Path>, markdown: String, save_format: Option<crate::data::recovery::SaveFormat>,
        recovery_id: Option<String>,
    ) -> bool {
        if !self.can_accept_tabs() || recovery_id.as_deref().is_some_and(|id| self.recovery_in_use(id)) {
            return false;
        }
        let restore = super::session_viewport::RestoreTab {
            recovery_id,
            detached_plain_text: save_format.as_ref().is_some_and(|format| format.plain_text),
            save_format,
            ..Default::default()
        };
        // 单文档模式下恢复草稿不替换当前内容，也不把草稿藏在不可见的标签里。
        if !self.settings.borrow().multi_tab_enabled && self.active_tab().is_some() {
            if let Some(window) = self.create_window() {
                window.load_recovered_document(path, markdown, restore);
                return true;
            }
        }
        self.load_recovered_document(path, markdown, restore);
        true
    }

    fn load_recovered_document(self: &Rc<Self>, path: Option<&Path>, markdown: String, restore: super::session_viewport::RestoreTab) {
        let Some(path) = path else {
            let page = self.create_tab_inner(
                None,
                DocumentSnapshot::default(),
                Some(markdown),
                "markdown",
                false,
                Some(restore),
            );
            self.tabs.borrow().set_selected_page(&page);
            return;
        };
        let path = path.to_path_buf();
        let path_for_task = path.clone();
        let this = self.clone();
        if let Some(id) = &restore.recovery_id {
            self.loading_recoveries.borrow_mut().insert(id.clone());
        }
        glib::spawn_future_local(async move {
            let recovered = markdown;
            let snapshot =
                match gio::spawn_blocking(move || read_document(&path_for_task)).await {
                    Ok(Ok(snapshot)) => snapshot,
                    _ => DocumentSnapshot::default(),
                };
            if let Some(id) = &restore.recovery_id {
                this.loading_recoveries.borrow_mut().remove(id);
            }
            if !this.can_accept_tabs() { return; }
            let page = this.create_restored_tab(LoadedTab {
                path: Some(path), snapshot, recovered_markdown: Some(recovered), read_only: false, restore,
            });
            this.tabs.borrow().set_selected_page(&page);
        });
    }

    fn create_tab_with_snapshot(
        self: &Rc<Self>,
        path: PathBuf,
        snapshot: DocumentSnapshot,
        recovered_markdown: Option<String>,
    ) -> adw::TabPage {
        self.create_tab_inner(Some(path), snapshot, recovered_markdown, "markdown", false, None)
    }

    /// 以只读方式打开的文档:新标签从一开始就是只读的。
    fn create_read_only_tab_with_snapshot(self: &Rc<Self>, path: PathBuf, snapshot: DocumentSnapshot) -> adw::TabPage {
        self.create_tab_inner(Some(path), snapshot, None, "markdown", true, None)
    }

    async fn close_for_replacement(self: &Rc<Self>, state: &Rc<TabState>) -> Option<i32> {
        if state.replacement.borrow().is_some() || state.close_after_save.get() || state.document.borrow().pending_save {
            return None;
        }
        let (sender, closed) = futures_channel::oneshot::channel();
        state.replacement.replace(Some(sender));
        let position = self.tabs.borrow().page_position(&state.page);
        self.tabs.borrow().close_page(&state.page);
        closed.await.ok()?;
        self.can_accept_tabs().then_some(position)
    }

    fn restore_tab_position(&self, page: &adw::TabPage, position: Option<i32>) {
        if let Some(pos) = position {
            let view = self.tabs.borrow();
            let pos = pos.min(view.n_pages() - 1);
            view.reorder_page(page, pos);
            let mut states = self.tab_states.borrow_mut();
            if let Some(index) = states.iter().position(|state| state.page == *page) {
                let state = states.remove(index);
                states.insert(pos as usize, state);
            }
        }
    }

    fn create_tab_blank_with_type(self: &Rc<Self>, document_type: &'static str) {
        if !self.settings.borrow().multi_tab_enabled {
            if let Some(state) = self.active_tab() {
                let this = self.clone();
                glib::spawn_future_local(async move {
                    if !this.tab_is_open(&state) || !state.page.is_selected() { return; }
                    if let Some(pos) = this.close_for_replacement(&state).await {
                        this.add_blank_document(document_type, Some(pos));
                    }
                });
                return;
            }
        }
        self.add_blank_document(document_type, None);
    }

    fn add_blank_document(self: &Rc<Self>, document_type: &str, position: Option<i32>) {
        let page = self.create_tab_inner(None, DocumentSnapshot::default(), None, document_type, false, None);
        self.restore_tab_position(&page, position);
        self.tabs.borrow().set_selected_page(&page);
    }

    fn create_tab_inner(
        self: &Rc<Self>,
        path: Option<PathBuf>,
        snapshot: DocumentSnapshot,
        recovered_markdown: Option<String>,
        document_type: &str,
        open_read_only: bool,
        // 会话恢复出来的标签带的上次的状态;平时打开的文档传 None。
        restore: Option<super::session_viewport::RestoreTab>,
    ) -> adw::TabPage {
        let restore = restore.unwrap_or_default();
        let document_type = match path.as_deref() {
            Some(path) => document_type_for(path),
            None if restore.detached_plain_text => "plainText",
            None => document_type,
        };
        let detection = detect(&snapshot.bytes);
        let decision = EncodingDecision::from_detection(&detection);
        let newline = detect_newline(&detection.decoded);
        // 复用恢复文件的标识，直到保存或明确丢弃。载入失败或进程中断也有原件。
        let document_id = glib::uuid_string_random().to_string();
        let recovery_id = restore.recovery_id
            .filter(|id| recovered_markdown.is_some() && !self.recovery_in_use(id))
            .unwrap_or_else(|| document_id.clone());

        let webview = EditorWebView::new(&self.context);
        webview.set_ctrl_wheel_zoom(self.settings.borrow().ctrl_wheel_zoom);
        // Keep an opaque native surface over the WebView until the editor has
        // loaded the document. The view still receives its viewport while loading.
        let content = gtk::Overlay::new();
        content.set_child(Some(webview.widget()));
        let startup_cover = gtk::Box::new(gtk::Orientation::Vertical, 0);
        startup_cover.add_css_class("view");
        content.add_overlay(&startup_cover);
        #[allow(deprecated)] // Named GTK colors are available on the supported GTK versions.
        if let Some(background) = self.window.style_context().lookup_color("view_bg_color") {
            webview.widget().set_background_color(&background);
        }
        let page = {
            let view = self.tabs.borrow();
            view.append(&content)
        };
        // 未命名文档在此取号:标签显示「未命名 N」,同窗口内不重号(对齐 macOS)。
        // 会话恢复出来的沿用上次的序号,并把窗口的计数推到它之后。
        let untitled_sequence = if path.is_none() {
            Some(match restore.untitled_sequence {
                Some(recorded) => {
                    self.untitled_counter.set(self.untitled_counter.get().max(recorded));
                    recorded
                }
                None => self.alloc_untitled_sequence(),
            })
        } else {
            None
        };
        // 只读:用户要求的,或者文件在磁盘上不可写(权限只读的文档锁定)。
        let read_only = ReadOnlyState::on_open(
            open_read_only,
            path.as_deref().map(crate::bridge::read_only::file_is_writable),
        );
        // 正文从磁盘重读时遵循当前文件。只有恢复缓冲区时才使用记录的保存格式。
        let (encoding, newline) = if path.is_none() || recovered_markdown.is_some() {
            restore.save_format.as_ref().and_then(|format| format.resolve()).unwrap_or_else(|| {
                if path.is_none() { self.new_document_defaults() } else { (decision, newline) }
            })
        } else {
            (decision, newline)
        };
        let document = TabDocument {
            path: path.clone(),
            disk: snapshot,
            encoding,
            newline,
            document_id: document_id.clone(),
            document_type: document_type.to_string(),
            dirty: recovered_markdown.is_some(),
            pending_save: false,
            recovered_markdown: recovered_markdown.clone(),
            pending_restart: None,
            untitled_sequence,
            read_only,
            save_as_path: None,
            restored_source_mode: restore.source_mode,
            encoding_before_conversion: None,
        };
        let tab_name = self.tab_display_name(&document);
        page.set_title(tab_name.as_str());
        if page.is_selected() { self.refresh_tab_mode(); }

        let session = Rc::new(RefCell::new(EditorSessionState::new()));
        session.borrow_mut().start_document(&document_id);

        let zoom = if self.settings.borrow().restore_zoom_on_open {
            (self.settings.borrow().zoom_percent.clamp(50, 300) as f64) / 100.0
        } else {
            1.0
        };
        webview.set_zoom_level(zoom);
        let state = Rc::new(TabState {
            page: page.clone(),
            webview: webview.clone(),
            startup_cover,
            session,
            document: RefCell::new(document),
            recovery_source: RefCell::new(None),
            zoom: std::cell::Cell::new(zoom),
            pinch_start_zoom: std::cell::Cell::new(None),
            source_mode: std::cell::Cell::new(false),
            frontend_ready_id: RefCell::new(None),
            outline: RefCell::default(),
            outline_position: std::cell::Cell::new(None),
            last_editor_status: RefCell::new(None),
            command_state: RefCell::new(crate::bridge::command_state::CommandState::default()),
            close_after_save: std::cell::Cell::new(false),
            waiting_for_tab_position: std::cell::Cell::new(false),
            discarding_draft: std::cell::Cell::new(false),
            replacement: RefCell::new(None),
            external_change_ui: std::cell::Cell::new(ExternalChangeUi::Idle),
            external_change_dialog: RefCell::new(None),
            noted_external_change: std::cell::Cell::new(None),
            read_only_after_save: std::cell::Cell::new(false),
            restart_watchdog: RefCell::new(None),
            formatting: std::cell::Cell::new(false),
            recovery_id,
            status_after_load: std::cell::RefCell::new(None),
            workspace_query: RefCell::new(None),
            viewport: RefCell::new(restore.viewport),
        });
        self.tab_states.borrow_mut().push(state.clone());
        // 第一个标签由 TabView 自动选中:记下来,第一次切换时才知道离开的是哪一页。
        if self.last_active_page.borrow().is_none() {
            *self.last_active_page.borrow_mut() = Some(page.clone());
        }
        log::debug!("[create_tab] document_id={document_id} path={path:?} title={tab_name}");

        {
            let this = self.clone();
            let state = state.clone();
            webview.connect_message(move |message| this.handle_editor_message(&state, message));
        }
        self.attach_drop_target(&state);

        self.send_after_ready(&state);
        // 启动时留下的提示(上次工作区/文件不可用)归这个标签:它载入完成时说。
        if let Some(notice) = self.startup_notice.borrow_mut().take() {
            *state.status_after_load.borrow_mut() = Some(notice);
        }

        webview.load_editor_page();
        if recovered_markdown.is_none() {
            if let Some(path) = &path {
                self.set_status(&self.tr_fmt("已打开 %@", &[&path.display()]));
            }
        } else {
            // 恢复载入:载入恢复内容并置脏(载入 payload 在 stylesApplied 回调读取)。
            state
                .document
                .borrow_mut()
                .recovered_markdown = recovered_markdown;
        }
        self.update_tab_title(&state);
        self.sync_image_root(&state);
        self.refresh_document_watcher();
        self.refresh_status_bar_content(&state);
        // 打开文档时在工作区树中定位选中(对齐 macOS revealWorkspacePath)。
        let path_for_reveal = state.document.borrow().path.clone();
        if self.restore_waiters.borrow().is_none() {
            if let Some(path) = path_for_reveal.as_deref() {
                self.sidebar.reveal_workspace_path(path);
            }
        }
        state.page.clone()
    }

    // ---- 内部 ----

    /// 状态栏当前文案(测试与诊断用)。
    pub fn status_text(&self) -> String {
        self.status_text.borrow().text().to_string()
    }

    pub(crate) fn set_status(self: &Rc<Self>, text: &str) {
        let label = self.status_text.borrow();
        let (visible, mode) = {
            let bar = &self.settings.borrow().status_bar;
            (
                bar.command_status_visible,
                bar.command_display_mode,
            )
        };
        label.set_visible(visible && mode != StatusBarCommandDisplayMode::Hidden);
        if !visible || mode == StatusBarCommandDisplayMode::Hidden {
            return;
        }
        label.set_text(text);
        if mode == StatusBarCommandDisplayMode::Temporary {
            // 临时显示:3 秒后清空;新消息重置计时。
            if let Some(old) = self.status_timeout.borrow_mut().take() {
                old.remove();
            }
            let label = label.clone();
            let timeout = glib::timeout_add_local_once(
                std::time::Duration::from_millis(3_000),
                move || label.set_text(""),
            );
            *self.status_timeout.borrow_mut() = Some(timeout);
        }
    }

    /// 编辑器页面的握手:ready → applyStyles → stylesApplied → loadDocument,外加查找栏的
    /// 本地化标签。每次调用都新接一轮只触发一次的回调——打开标签时调一次,重启编辑器
    /// (页面重载)时再调一次,握手就重走一遍;上一轮的回调都已触发过,不会重复。
    fn send_after_ready(self: &Rc<Self>, state: &Rc<TabState>) {
        // 与冒烟同构:ready → applyStyles → loadDocument。
        // ready 回调经 TabState 的共享 RefCell 通道注册(闭包捕获 state 克隆,无借用逃逸)。
        // ready 携带页面自生成的占位 documentId;对齐 Android:宿主采纳占位 id
        // 重绑会话,applyStyles 用占位 id 发(页面回执才匹配;loadDocument 载荷
        // 使页面切换到宿主 id,documentLoaded 起两边一致)。
        let pending: Rc<RefCell<bool>> = Rc::new(RefCell::new(true));
        let webview = state.webview.clone();
        let state_for_ready = state.clone();
        let pending_for_ready = pending.clone();
        let this = self.clone();
        state.webview.connect_on_message_type(EditorMessageType::Ready, move || {
            let mut flag = pending_for_ready.borrow_mut();
            if !*flag {
                return;
            }
            *flag = false;
            drop(flag);
            let frontend_id = state_for_ready
                .frontend_ready_id
                .borrow()
                .clone()
                .unwrap_or_else(|| state_for_ready.document.borrow().document_id.clone());
            {
                let mut session = state_for_ready.session.borrow_mut();
                session.start_document(&frontend_id);
            }
            state_for_ready.document.borrow_mut().document_id = frontend_id.clone();
            log::debug!("[create_tab] 采纳页面占位 document_id={frontend_id}");
            // 样式目录随首拍下发(内核只在 applyStyles 里拿到 base.css、排版样式与配色)。
            let apply = HostMessage::apply_styles(&frontend_id, this.apply_styles_payload());
            webview.post_to_editor(&apply);
        });
        // stylesApplied → 设置下发 → loadDocument(时序链第二拍)。
        let webview = state.webview.clone();
        let state_for_styles = state.clone();
        let this_for_settings = self.clone();
        let pending_styles: Rc<RefCell<bool>> = Rc::new(RefCell::new(true));
        let pending_styles_for_cb = pending_styles.clone();
        state.webview.connect_on_message_type(EditorMessageType::StylesApplied, move || {
            let mut flag = pending_styles_for_cb.borrow_mut();
            if !*flag {
                return;
            }
            *flag = false;
            drop(flag);
            // 文档还没载入,但编辑器已经建好:此刻下发字号、缩进、语言等设置,
            // loadDocument 创建源码编辑器与文档视图时就会用上。消息走已有 command 通道,
            // 不改协议;内核在 documentLoaded=false 时放行这些文档无关的设置。

            let highlight = this_for_settings.send_editor_settings(&state_for_styles, true);
            // 重启编辑器的回放:重启前记下的内容与状态原样放回去(脏的照旧脏,干净的照旧
            // 干净)。取走之后清掉,只管这一次载入。
            let restart = state_for_styles.document.borrow_mut().pending_restart.take();
            let payload = match restart {
                Some(snapshot) => super::editor_restart::replay_payload(&snapshot),
                None => {
                    let document = state_for_styles.document.borrow();
                    let markdown = document
                        .recovered_markdown
                        .clone()
                        .unwrap_or_else(|| detect(&document.disk.bytes).decoded);
                    let initial_dirty = document.recovered_markdown.is_some();
                    let document_type = document.document_type.clone();
                    let read_only = document.read_only.read_only;
                    drop(document);
                    // 首次载入(打开文档、会话恢复):源码模式与阅读位置、选区都是会话
                    // 恢复带来的才有内容,平时打开的文档这几项都是空的。
                    let source_mode = state_for_styles.document.borrow_mut().restored_source_mode;
                    let mut payload = serde_json::json!({
                        "markdown": markdown,
                        "documentType": document_type,
                        "readOnly": read_only,
                        "initialDirty": initial_dirty,
                        "sourceMode": source_mode,
                        "restoreViewState": true,
                    });
                    for (key, value) in state_for_styles.viewport.borrow().load_fields().as_object().expect("视口字段是对象") {
                        payload[key] = value.clone();
                    }
                    payload
                }
            };
            let document_id = state_for_styles.document.borrow().document_id.clone();
            let load = HostMessage::load_document(&document_id, payload);
            webview.post_to_editor(&load);
            // 高亮依赖已加载的文档，在 loadDocument 之后按顺序发送。
            if let Some(value) = highlight {
                this_for_settings.send_command(&state_for_styles, "setCodeHighlightVisible", &value);
            }
        });
        let _ = pending_styles;
        // localizeFindBar:载荷键对齐 Windows EditorHostController.SendFindBarLocalization。
        {
            let webview = state.webview.clone();
            let lang = self.lang();
            let state_for_loc = state.clone();
            let pending_loc: Rc<RefCell<bool>> = Rc::new(RefCell::new(true));
            let pending_loc_cb = pending_loc.clone();
            state.webview.connect_on_message_type(EditorMessageType::Ready, move || {
                let mut flag = pending_loc_cb.borrow_mut();
                if !*flag {
                    return;
                }
                *flag = false;
                drop(flag);
                // 块手柄菜单的标题升降与 Windows 用同一组短标签。
                let localize = HostMessage {
                    protocol_version: 1,
                    message_type: crate::bridge::messages::HostMessageType::LocalizeFindBar,
                    // 页面入站校验要求 documentId 非空(对齐 macOS:带会话 id)。
                    document_id: state_for_loc.document.borrow().document_id.clone(),
                    revision: 0,
                    request_id: None,
                    payload: Some(serde_json::json!({
                        "alertNote": tr_text(&lang, "备注"),
                        "alertTip": tr_text(&lang, "提示"),
                        "alertImportant": tr_text(&lang, "重要"),
                        "alertWarning": tr_text(&lang, "警告"),
                        "alertCaution": tr_text(&lang, "注意"),
                        "formatPromoteHeading": tr_text(&lang, "标+"),
                        "formatDemoteHeading": tr_text(&lang, "标-"),
                    })),
                };
                webview.post_to_editor(&localize);
            });
        }
    }

    fn handle_editor_message(self: &Rc<Self>, state: &Rc<TabState>, message: EditorMessage) {
        // M2 会话纪律接入运行时:ready 直通(握手前 documentId 尚未绑定),
        // 其余消息过门控;拒绝时 log::warn 不静默(Plan Global Constraint)。
        // ready 与空 documentId 的消息(文档加载前的前端 UI 初始化)直通,
        // 与桌面端行为一致;其余消息过会话门控。
        if message.message_type == EditorMessageType::Ready {
            // 记录页面占位 id(send_after_ready 的 ready 回调采纳,对齐 Android)。
            if !message.document_id.is_empty() {
                *state.frontend_ready_id.borrow_mut() = Some(message.document_id.clone());
            }
        } else if !message.document_id.is_empty() {
            let decision = state.session.borrow().accept(&message);
            match decision {
                crate::bridge::session_state::AcceptDecision::Accept => {
                    state.session.borrow_mut().confirm(&message);
                }
                other => {
                    log::warn!(
                        "[bridge] 拒绝消息 type={} doc={} rev={}: {other:?} (会话 doc={})",
                        message.message_type_name(),
                        message.document_id,
                        message.revision,
                        state.session.borrow().document_id()
                    );
                    // 「图表另存为」的回包被拒(文档在出图期间改过):这次请求就此作废,
                    // 不等超时——那时再弹「图像导出超时」,对一个早已不成立的请求是错的。
                    if message.message_type == EditorMessageType::MermaidImageExport {
                        if let Some(request_id) = message.request_id.as_deref() {
                            self.mermaid_export_requests.borrow_mut().remove(request_id);
                        }
                    }
                    return;
                }
            }
        }
        self.dispatch_editor_message(state, message);
    }

    fn dispatch_editor_message(self: &Rc<Self>, state: &Rc<TabState>, message: EditorMessage) {
        match message.message_type {
            EditorMessageType::Ready => { /* ready 握手由 send_after_ready 的类型化回调处理 */ }
            EditorMessageType::StylesApplied => {
                // loadDocument 在 ready 闭包链里发送;此处确认样式落地。
            }
            EditorMessageType::DocumentLoaded => {
                let document_id = message.document_id.clone();
                if document_id == state.document.borrow().document_id {
                    state.startup_cover.set_visible(false);
                    if let Some(query) = state.workspace_query.take() {
                        if self.active_tab().is_some_and(|active| active.page == state.page) {
                            self.find_workspace_query(&query);
                        }
                    }
                    // 新文档载入了:记着的阅读位置作废(选区不动,见 Viewport::note_loaded)。
                    state.viewport.borrow_mut().note_loaded();
                    // 重新加载、切换编码这类载入有自己的话要说:由发起载入的地方留在这里。
                    // 打开标签时状态栏已经报过路径(「已打开 %@」);载入完成只报一声,
                    // 与 macOS 的 statusText = "已加载" 一致。
                    let status = state.status_after_load.borrow_mut().take().unwrap_or_else(|| self.tr_text("已加载"));
                    self.set_status(&status);
                }
            }
            EditorMessageType::DirtyChanged => {
                let dirty = message
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.get("dirty"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                state.document.borrow_mut().dirty = dirty;
                self.schedule_recovery(state, dirty);
                self.update_tab_title(state);
            }
            EditorMessageType::RequestSave => self.save_tab(state),
            EditorMessageType::Snapshot => self.handle_snapshot(state, &message),
            EditorMessageType::ContextMenuRequested => self.show_context_menu(state, &message),
            EditorMessageType::BlockMenuRequested => self.show_context_menu(state, &message),
            EditorMessageType::CommandStateChanged => {
                // 内核在每次选区或文档变化后发这条:右键菜单与编辑命令都以它为准。
                let command_state = crate::bridge::command_state::CommandState::new(message.payload.as_ref());
                let source_mode = command_state.source_mode();
                *state.command_state.borrow_mut() = command_state;
                if state.page.is_selected() {
                    self.queue_application_menu(false);
                }
                if state.source_mode.replace(source_mode) != source_mode {
                    self.refresh_status_bar_content(state);
                    if state.page.is_selected() && self.find_bar.is_search_mode() && !self.find_entry.text().is_empty() {
                        // 源码包含 Markdown 标记，不能沿用可视化模式的匹配数。
                        self.find_count.set_text("");
                        self.refind();
                    }
                }
            }
            EditorMessageType::OutlineChanged => {
                // 内核发 {headings:[...]};兼容旧键 items。
                let items = message
                    .payload
                    .as_ref()
                    .and_then(|payload| {
                        payload
                            .get("headings")
                            .or_else(|| payload.get("items"))
                    })
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                *state.outline.borrow_mut() = items;
                if state.page.is_selected() {
                    self.restore_outline(state);
                }
            }
            EditorMessageType::EditorStatusChanged => self.update_status_from_editor(state, &message),
            EditorMessageType::CommandResult => {
                // 粘贴命令先看:回包里除了成功与否还有结果类型,状态栏报哪一句由它决定。
                if let Some(pending) = message.request_id.as_deref().and_then(|request_id| self.paste_requests.borrow_mut().remove(request_id)) {
                    let reply = CommandReply::from_payload(message.payload.as_ref());
                    self.show_paste_status(paste_status(&reply, pending.source_mode, pending.requests_formatted));
                    return;
                }
                // 带 requestId 的命令在这里等回包;没登记过的 requestId 一律丢弃。
                let success = message.payload.as_ref().and_then(|p| p.get("success")).and_then(|v| v.as_bool()).unwrap_or(false);
                let done = message.request_id.as_deref().and_then(|request_id| self.command_requests.borrow_mut().remove(request_id));
                if let Some(done) = done {
                    done(success);
                }
            }
            // 复制命令等的就是这条:内核导出的选区(text / markdown / html)。
            EditorMessageType::SelectionExport => {
                let Some(done) = message.request_id.as_deref().and_then(|request_id| self.selection_export_requests.borrow_mut().remove(request_id)) else {
                    return;
                };
                done(self.clone(), Ok(SelectionExport::from_payload(message.payload.as_ref())));
            }
            // 「图表另存为」等的就是这条:内核渲染好的图表(base64),按请求时的格式校验。
            // 没登记过的 requestId 一律丢弃。回包属于哪个标签由分发它的 `state` 决定;
            // 文档在出图期间改过的话,回包在会话门控那里就被拒了,到不了这里。
            EditorMessageType::MermaidImageExport => {
                let Some((expected, done)) = message
                    .request_id
                    .as_deref()
                    .and_then(|request_id| self.mermaid_export_requests.borrow_mut().remove(request_id))
                else {
                    return;
                };
                done(self.clone(), crate::documents::mermaid_export::parse_export(message.payload.as_ref(), expected));
            }
            // 键盘粘贴走 WebKit 的原生路径:内核在 paste 事件里发现图片时交给宿主,
            // 宿主按「粘贴」的同一套策略读剪贴板(不接的话,粘贴截图没有任何反应)。
            EditorMessageType::PasteImage => self.paste_clipboard_into(state.clone(), false),
            // dropFiles:从别的程序拖进来的文件由 WebView 上的放置目标截获(见 attach_drop_target),
            // 页面收不到那次放置,这条消息到不了;到了也只带数量、不带路径,无事可做。
            EditorMessageType::ExportContent => {
                // 导出窗口 / 导出流程按 requestId 登记的回调;别的回包一律丢弃。
                let Some(request_id) = message.request_id.as_deref() else {
                    return;
                };
                if let Some(done) = self.export_requests.borrow_mut().remove(request_id) {
                    let html = message
                        .payload
                        .as_ref()
                        .and_then(|p| p.get("html"))
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    match html {
                        Some(html) => done(Ok(html)),
                        None => done(Err(self.tr_fmt("导出失败：%@", &[&self.tr_text("没有可导出的文档")]))),
                    }
                }
            }
            EditorMessageType::OpenLink => {
                if let Some(url) = message
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.get("url"))
                    .and_then(|v| v.as_str())
                {
                    self.open_link(url);
                }
            }
            EditorMessageType::ZoomWheel => {
                if !self.settings.borrow().ctrl_wheel_zoom {
                    return;
                }
                let delta = message
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.get("deltaY"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                self.adjust_zoom(state, delta);
            }
            EditorMessageType::PinchZoom => self.handle_pinch_zoom(state, &message),
            EditorMessageType::Error => {
                let text = message
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.get("message"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| self.tr_text("未知错误"));
                self.set_status(&self.tr_fmt("错误：%@", &[&text]));
            }
            // selectionChanged:记下这个模式下的选区,会话恢复时放回去。可视化与源码的位置
            // 是两套坐标,按消息里的 sourceMode 各记各的。
            EditorMessageType::SelectionChanged => {
                let payload = message.payload.as_ref();
                let Some((from, to)) = (payload.and_then(|p| p.get("from")).and_then(|v| v.as_i64()))
                    .zip(payload.and_then(|p| p.get("to")).and_then(|v| v.as_i64()))
                else {
                    return;
                };
                let source_mode = payload.and_then(|p| p.get("sourceMode")).and_then(|v| v.as_bool()).unwrap_or(false);
                state.viewport.borrow_mut().note_selection(source_mode, from, to);
            }
            // outlineSelectionChanged:光标所在标题位置,侧栏大纲就近选中
            // (对齐 macOS outlineSelectionChanged)。
            EditorMessageType::OutlineSelectionChanged => {
                if let Some(position) = message
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.get("position"))
                    .and_then(|v| v.as_i64())
                {
                    state.outline_position.set(Some(position));
                    if state.page.is_selected() {
                        self.sidebar.highlight_outline_position(position);
                    }
                }
            }
            // 代码块的语言按钮:弹出语言选择器,选定后给那个位置的代码块声明。
            EditorMessageType::CodeBlockLanguageRequested => {
                let payload = message.payload.as_ref();
                let position = payload.and_then(|payload| payload.get("position")).and_then(|v| v.as_i64());
                let language = payload.and_then(|payload| payload.get("language")).and_then(|v| v.as_str());
                if let (Some(position), Some(language)) = (position, language) {
                    self.pick_code_language_at(state, position, language);
                }
            }
            // 代码块的复制按钮(含 Front Matter):文本写进剪贴板。
            EditorMessageType::CopyCodeBlockRequested => {
                if let Some(text) = message.payload.as_ref().and_then(|payload| payload.get("text")).and_then(|v| v.as_str()) {
                    self.copy_code_block_text(text);
                }
            }
            // 查找结果:「当前 / 总数」。没有匹配时内核报 total = 0。
            EditorMessageType::CodeFormatRequested => self.format_code_block(state, message),
            EditorMessageType::FindResult => {
                if state.page.is_selected() {
                    self.show_find_count(message.payload.as_ref());
                }
            }
            // 内核自己找不到脚注的另一半时报这两条(经文档链接跳转、引用被改坏时)。
            EditorMessageType::FootnoteDefinitionMissing => {
                alert(&self.window, &self.tr_text("未找到该脚注的定义！"), &self.language());
            }
            EditorMessageType::FootnoteReferenceMissing => {
                alert(&self.window, &self.tr_text("找不到引用！"), &self.language());
            }
            _ => {}
        }
    }

    fn schedule_recovery(self: &Rc<Self>, state: &Rc<TabState>, dirty: bool) {
        if !dirty {
            return;
        }
        if state.recovery_source.borrow().is_some() {
            return;
        }
        let this = self.clone();
        let state_for_timer = state.clone();
        let source = glib::timeout_add_local(std::time::Duration::from_millis(RECOVERY_DEBOUNCE_MS), move || {
            *state_for_timer.recovery_source.borrow_mut() = None;
            this.write_recovery_snapshot(&state_for_timer);
            glib::ControlFlow::Break
        });
        *state.recovery_source.borrow_mut() = Some(source);
    }

    fn write_recovery_snapshot(self: &Rc<Self>, state: &Rc<TabState>) {
        let document = state.document.borrow();
        if !document.dirty {
            return;
        }
        // 内容:发起快照请求,回包在 handle_snapshot 的 recovery 分支落盘。
        drop(document);
        state
            .webview
            .post_to_editor(&crate::bridge::messages::HostMessage::request_snapshot(
                &state.document.borrow().document_id,
                0,
                "recovery",
            ));
    }

    fn handle_snapshot(self: &Rc<Self>, state: &Rc<TabState>, message: &EditorMessage) {
        if message.request_id.as_deref() == Some("close-draft") {
            if message.document_id == state.document.borrow().document_id && state.discarding_draft.get() {
                state.viewport.borrow_mut().note_position(message.payload.as_ref());
                let text = message.payload.as_ref().and_then(|p| p.get("markdown")).and_then(|v| v.as_str());
                self.finish_draft_close(state, text);
            }
            return;
        }
        if message.request_id.as_deref() == Some("tab-position") {
            if message.document_id == state.document.borrow().document_id {
                state.viewport.borrow_mut().note_position(message.payload.as_ref());
                self.finish_tab_position(state);
            }
            return;
        }
        let Some(markdown) = message
            .payload
            .as_ref()
            .and_then(|payload| payload.get("markdown"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
        else {
            return;
        };
        let request_id = message.request_id.as_deref().unwrap_or("");
        // 每一次快照回包都带着此刻的阅读位置:记下来,会话恢复时回到这里。
        state.viewport.borrow_mut().note_position(message.payload.as_ref());
        if request_id == "copy-contents" {
            if let Some(display) = gtk::gdk::Display::default() {
                display.clipboard().set_text(&markdown);
            }
            self.set_status(&self.tr_text("已复制"));
            return;
        }
        if request_id == "recovery" {
            self.persist_dirty_snapshot(state, markdown, message.revision);
            return;
        }

        if request_id == CLOSE_SNAPSHOT_REQUEST {
            // 关窗前要的快照:落盘,再看是不是到齐了。已经不在等了(看门狗到过头、
            // 窗口已经在关)就只落盘。
            self.note_close_snapshot(state, markdown, message.revision);
            return;
        }

        if request_id == RESTART_SNAPSHOT_REQUEST {
            // 重启编辑器的快照:取当前内容与状态,然后重载页面。已经不在等这次回包了
            // (看门狗到过头)就什么都不做——迟到的回包不能重载一个用户以为没重启的编辑器。
            if state.restart_watchdog.borrow().is_none() {
                return;
            }
            let (dirty, document_type, read_only) = {
                let document = state.document.borrow();
                (document.dirty, document.document_type.clone(), document.read_only.read_only)
            };
            match super::editor_restart::RestartSnapshot::from_reply(
                message.payload.as_ref(),
                dirty,
                &document_type,
                read_only,
            ) {
                Some(snapshot) => {
                    self.persist_dirty_snapshot(state, markdown, message.revision);
                    self.begin_editor_restart(state, snapshot);
                }
                None => {
                    // 回包里没有内容:不重载(重载了却放不回内容,修改就丢了)。
                    if let Some(watchdog) = state.restart_watchdog.borrow_mut().take() {
                        watchdog.remove();
                    }
                    self.set_status(&self.tr_text("编辑器重启失败"));
                }
            }
            return;
        }
        let document = state.document.borrow();
        let document_id = document.document_id.clone();
        let encoding = document.encoding;
        let newline = document.newline.clone();
        let path = document.path.clone();
        let disk_snapshot = document.disk.clone();
        let pending_save = document.pending_save;
        drop(document);
        if !pending_save || request_id != "save" {
            return;
        }
        if message.document_id != document_id {
            log::warn!("[save] 快照文档 id 不匹配:{}", message.document_id);
            return;
        }
        // 保存会话:按原编码与换行回写。
        let normalized = apply_newline(&markdown, newline);
        // 另存为到别的路径:不比对基线(要不要替换是保存对话框问过了的)。
        // 标志进来就取走,无论这次成败都不留给下一次保存。
        let destination = state.document.borrow_mut().save_as_path.take();
        // 这次保存请求到此为止,无论成不成。
        state.document.borrow_mut().pending_save = false;
        // 「转换并保存为此编码」:当前内容里有目标编码写不进去的字符就不写——写进去的话
        // 那些字符会被换成数字字符引用,文件里多出原文没有的东西。编码退回原来的。
        let converting = state.document.borrow_mut().encoding_before_conversion.take();
        if !encoding.can_encode_losslessly(&normalized) {
            let name = encoding.display_name();
            // 编码退回原来的(连同 BOM 等标记)。文档原来干不干净还那样:这里的 dirty 从没动过
            // (对齐 macOS:转换失败不改 isDirty)。
            if let Some(previous) = converting {
                state.document.borrow_mut().encoding = previous;
            }
            self.set_status(&self.tr_fmt("当前内容无法无损转换为 %@。", &[&name]));
            self.refresh_status_bar_content(state);
            self.after_save_attempt(state, false);
            return;
        }
        if destination.as_deref().is_some_and(|target| self.has_open_document(target)) {
            if let Some(previous) = converting {
                state.document.borrow_mut().encoding = previous;
            }
            self.set_status(&self.tr_text("目标文件已打开，请另选保存位置"));
            self.after_save_attempt(state, false);
            return;
        }
        let bytes = encoding.encode(&normalized);
        let save_target = destination.clone().or(path);
        let result = match &save_target {
            Some(path) if destination.is_some() => write_document_as(path, &bytes).map(|_| path.clone()),
            Some(path) => write_document(path, &bytes, &disk_snapshot).map(|_| path.clone()),
            None => Err(WriteError::Io(std::io::Error::other(crate::l10n::t("无目标路径")))),
        };
        let saved = result.is_ok();
        match result {
            Ok(path) => self.finish_save(state, &path, &document_id, message.revision, &markdown),
            // 磁盘上的文件被别的程序改过:交给用户选(取消 / 重新加载 / 另存为 / 覆盖)。
            // 当前内容就在手里的 bytes 里,覆盖与另存为都用它。
            Err(WriteError::Conflict) if save_target.is_some() => {
                self.present_save_conflict(state, document_id.clone(), message.revision, save_target.expect("有目标路径"), bytes, markdown.clone());
                return;
            }
            Err(WriteError::Conflict) => self.set_status(&self.tr_text("文件已在外部修改")),
            Err(WriteError::Io(err)) => {
                self.set_status(&self.tr_fmt("保存失败：%@", &[&err]));
            }
        }
        self.after_save_attempt(state, saved);
    }

    /// 弹「是否保存」确认框,问完把响应交给 `done`(见 ui::disposition)。关标签、转只读、
    /// 关窗、退出共用这一份:标题、说明、按钮上的字都由 `decision` 定。选了保存之后的续做
    /// 由调用方在 `done` 里安排(见 close_after_save / read_only_after_save)。
    ///
    /// 对话框会抢编辑器的键盘焦点:弹出前布防选区看护,关闭时收防并把焦点交还编辑器。
    fn ask_disposition(
        self: &Rc<Self>,
        decision: super::disposition::Decision,
        name: &str,
        done: impl Fn(&Rc<Self>, &str) + 'static,
    ) {
        use super::disposition as dispo;
        let buttons = dispo::buttons(decision);
        let dialog = adw::MessageDialog::builder()
            .heading(dispo::heading(decision, name, &self.lang()))
            .body(dispo::body(decision, &self.lang()))
            .transient_for(&self.window)
            .modal(true)
            .build();
        dialog.add_response(dispo::RESPONSE_CANCEL, &self.tr_text("取消"));
        dialog.add_response(dispo::RESPONSE_DISCARD, &self.tr_text(buttons.discard));
        dialog.add_response(dispo::RESPONSE_SAVE, &self.tr_text(buttons.save));
        dialog.set_response_appearance(dispo::RESPONSE_SAVE, adw::ResponseAppearance::Suggested);
        dialog.set_close_response(dispo::RESPONSE_CANCEL);
        // 看护对着弹出那一刻的活动标签;关窗时被问的可能不是活动的那个。
        // MessageDialog 是 GTK 窗口(不是 AdwDialog),没有「关闭」通知:点按钮、Esc、关掉
        // 窗口,最后都会 hide,在它上面收防并把焦点交还编辑器。
        let guard = self.selection_guard();
        (guard.arm)();
        let weak = Rc::downgrade(self);
        dialog.connect_hide(move |_| {
            (guard.release)();
            if let Some(window) = weak.upgrade() {
                window.settle_after_dialog();
            }
        });
        let this = self.clone();
        dialog.connect_response(None, move |_, response| {
            done(&this, response);
        });
        dialog.present();
    }

    /// 对话框关闭之后:焦点若停在标题栏的控件上(对话框是从菜单打开的时候),交还编辑器。
    fn settle_after_dialog(self: &Rc<Self>) {
        let this = self.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
            if this.focus_should_return_to_editor() {
                if let Some(state) = this.active_tab() {
                    state.webview.widget().grab_focus();
                    state.webview.run_script("window.__markleafLinux && window.__markleafLinux.refocusEditor()");
                }
            }
        });
    }

    /// 一次保存尝试(成功、失败或用户取消)之后的收尾:确认框里选了「保存」的关闭与「保存后转只读」
    /// 只在真的写出去之后才继续。
    fn after_save_attempt(self: &Rc<Self>, state: &Rc<TabState>, saved: bool) {
        if state.close_after_save.replace(false) {
            state.webview.widget().set_sensitive(true);
            if saved {
                self.tabs.borrow().close_page(&state.page);
            } else {
                state.replacement.take();
            }
        }
        // 「保存后转只读」:保存失败(冲突等)就不转,内容原样留着等用户处置。
        if state.read_only_after_save.replace(false) && saved {
            self.apply_read_only(state, true);
        }
        // 关窗确认里选了「保存」:存成了接着问下一个未保存的标签,没存成就中止关窗。
        if let Some(watchdog) = self.close_save_watchdog.borrow_mut().take() {
            watchdog.remove();
        }
        if let Some(next_asked) = self.close_save_next.borrow_mut().take() {
            if saved {
                self.ask_next_unsaved(next_asked);
            } else {
                self.close_prompts_cancelled();
            }
        }
    }

    /// 一次保存没走到写盘那一步就被取消了(另存为没选位置):等着这次保存结果的关窗确认
    /// 中止,窗口留着。
    fn save_did_not_happen(self: &Rc<Self>, state: &Rc<TabState>) {
        state.replacement.take();
        if self.close_save_next.borrow_mut().take().is_some() {
            self.close_prompts_cancelled();
        }
    }

    /// 写盘成功后的收尾:磁盘基线、markSaved、文档类型、清恢复快照、状态栏、标题。
    fn finish_save(self: &Rc<Self>, state: &Rc<TabState>, path: &Path, document_id: &str, revision: i64, saved: &str) {
        // 只有写盘成功才提交路径、监视器和只读状态的变更。
        if state.document.borrow().path.as_deref() != Some(path) {
            {
                let mut doc = state.document.borrow_mut();
                doc.path = Some(path.to_owned());
                doc.disk = DocumentSnapshot::default();
                doc.untitled_sequence = None;
            }
            self.refresh_read_only_after_move(state);
            self.sync_image_root(state);
            self.refresh_document_watcher();
            let mut settings = self.settings.borrow_mut();
            if settings.record_recent_files {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                settings.remember_recent_file(&path.to_string_lossy(), &name);
                crate::app::persist_settings(&settings);
            }
        }
        // 更新磁盘基线,回 markSaved,清恢复快照。
        if let Ok(fresh) = read_document(path) {
            state.document.borrow_mut().disk = fresh;
        }
        state.document.borrow_mut().dirty = false;
        state
            .webview
            .post_to_editor(&HostMessage::mark_saved(document_id, revision, saved));
        Self::sync_document_type(state, path);
        let (_config, state_dir) = crate::app::storage_dirs();
        discard_recovery(&state_dir.join("recovery"), &state.recovery_id);
        self.set_status(&self.tr_fmt("已保存 %@", &[&path.display()]));
        self.update_tab_title(state);
    }

    // 另存为、工作区重命名都可能改变扩展名。
    fn sync_document_type(state: &TabState, path: &Path) {
        let next = document_type_for(path);
        if state.document.borrow().document_type != next {
            state.document.borrow_mut().document_type = next.to_owned();
            let payload = serde_json::json!({ "documentType": next });
            state.webview.post_to_editor(&HostMessage::set_document_type(&state.document.borrow().document_id, payload));
        }
    }

    /// 保存被外部修改挡下:问用户怎么处理(对齐 Windows 的冲突对话框)。
    /// `bytes` 是这次要写的内容,已经按原编码与换行编好。
    fn present_save_conflict(
        self: &Rc<Self>,
        state: &Rc<TabState>,
        document_id: String,
        revision: i64,
        path: PathBuf,
        bytes: Vec<u8>,
        markdown: String,
    ) {
        // 「文件已在外部修改」正开着(用户看到提示后直接按了保存):这一个取代它——
        // 用户此刻要的是保存,冲突对话框的选项正是为此准备的。
        if state.external_change_ui.get() == ExternalChangeUi::Asking {
            state.external_change_ui.set(ExternalChangeUi::Superseded);
            if let Some(open) = state.external_change_dialog.borrow_mut().take() {
                open.close();
            }
        }
        state.external_change_ui.set(ExternalChangeUi::SaveConflict);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        let dialog = adw::MessageDialog::builder()
            .heading(self.tr_text("检测到外部修改"))
            .body(self.tr_fmt("磁盘上的“%@”已被其他程序修改。MarkLeaf 不会静默覆盖该版本。\n\n请选择如何处理当前编辑内容：", &[&name]))
            .transient_for(&self.window)
            .modal(true)
            .build();
        dialog.add_response("cancel", &self.tr_text("取消"));
        dialog.add_response("reload", &self.tr_text("重新加载"));
        dialog.add_response("save-as", &self.tr_text("另存为…"));
        super::conflict_compare::attach(&dialog, path.clone(), markdown.clone());
        dialog.add_response("overwrite", &self.tr_text("强制覆盖"));
        dialog.set_response_appearance("overwrite", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let this = self.clone();
        let state_for_dialog = state.clone();
        dialog.connect_response(None, move |dialog, response| {
            dialog.close();
            if state_for_dialog.external_change_ui.get() == ExternalChangeUi::SaveConflict {
                state_for_dialog.external_change_ui.set(ExternalChangeUi::Idle);
            }
            // 对话框开着的时候标签可能已经关了:那就什么都不做。
            if !this.tab_is_open(&state_for_dialog) {
                return;
            }
            match ConflictChoice::from_response(response) {
                ConflictChoice::Cancel => {
                    this.set_status(&this.tr_text("已取消保存，外部版本未被覆盖"));
                    this.after_save_attempt(&state_for_dialog, false);
                }
                ConflictChoice::Reload => {
                    // 保存没成、改为重读磁盘:这次关窗确认中止,窗口留着。否则 after_save_attempt
                    // 不会来,关窗队列会一直等着一个已经不会发生的结果。
                    this.save_did_not_happen(&state_for_dialog);
                    this.reload_after_conflict(&state_for_dialog);
                }
                ConflictChoice::SaveAs => this.save_bytes_as(&state_for_dialog, document_id.clone(), revision, bytes.clone(), markdown.clone()),
                ConflictChoice::Overwrite => match write_document_as(&path, &bytes) {
                    Ok(()) => {
                        this.finish_save(&state_for_dialog, &path, &document_id, revision, &markdown);
                        this.after_save_attempt(&state_for_dialog, true);
                    }
                    Err(err) => {
                        this.set_status(&this.tr_fmt("保存失败：%@", &[&err.to_string()]));
                        this.after_save_attempt(&state_for_dialog, false);
                    }
                },
            }
        });
        dialog.present();
    }

    /// 文档目录有动静之后:逐个有路径的标签,看磁盘上的文件相对基线变了没有,再按
    /// macOS 的 TabExternalChangePolicy 行事(conflict::external_change)。
    ///
    /// 基线是上次读入或保存后记下的磁盘内容(`document.disk`)。自己保存时基线同步更新,
    /// 所以自己的写盘(包括保存后 inotify 报出的那串事件)比对面上一致,什么都不发生。
    fn check_external_changes(self: &Rc<Self>) {
        // 窗口已经在关了(关窗放行之后对象可能还活一会儿):不再为它的文档弹框。
        if self.closing.get() {
            return;
        }
        let states: Vec<Rc<TabState>> = self.tab_states.borrow().clone();
        for state in states {
            // 这个标签正有对话框在等用户回答,或者正在重读磁盘:别再叠一个。
            if state.external_change_ui.get() != ExternalChangeUi::Idle {
                continue;
            }
            let (path, baseline) = {
                let document = state.document.borrow();
                match document.path.clone() {
                    Some(path) => (path, document.disk.clone()),
                    None => continue,
                }
            };
            // 基线还没建立(文档刚另存为到新路径、还没写出去)时无从比较:等写完再说。
            if baseline.path.as_os_str().is_empty() {
                continue;
            }
            let dirty = state.document.borrow().dirty;
            let disk = read_document(&path);
            // 读不出来(被删了)也算变了。
            let change = external_change(dirty, disk.is_ok(), !disk_matches(&baseline, &disk));
            match change {
                ExternalChange::Ignore => state.noted_external_change.set(None),
                ExternalChange::KeepPending | ExternalChange::ShowMissing => self.note_external_change(&state, change),
                ExternalChange::Reload | ExternalChange::PresentConflict => self.present_external_change(&state, path),
            }
        }
    }

    /// 文件被删了:内容不动,只在状态栏说一声。同目录里别的文件一动都会引来一次检查,
    /// 所以同一句话说一次就记下;文件回来之后(下一次检查判为无关)才清掉。
    fn note_external_change(self: &Rc<Self>, state: &Rc<TabState>, change: ExternalChange) {
        if state.noted_external_change.replace(Some(change)) == Some(change) {
            return;
        }
        self.tell_if_active(state, &self.external_change_notice(change));
    }

    /// 「文件已被外部删除」在状态栏上的说法(有没有未保存的修改,说法不同)。
    fn external_change_notice(&self, change: ExternalChange) -> String {
        match change {
            ExternalChange::KeepPending => self.tr_text("文件已被外部删除，当前内容未保存"),
            _ => self.tr_text("文件已被外部删除"),
        }
    }

    /// 状态栏是整个窗口共用的:只有说的正是当前标签时才写,免得张冠李戴。
    fn tell_if_active(self: &Rc<Self>, state: &Rc<TabState>, text: &str) {
        if self.tab_is_active(state) {
            self.set_status(text);
        }
    }

    fn tab_is_active(self: &Rc<Self>, state: &Rc<TabState>) -> bool {
        self.tabs.borrow().selected_page().as_ref() == Some(&state.page)
    }

    /// 「文件已在外部修改」:别的程序改了正在打开的文件。重新加载 / 忽略。
    /// 文档干净时也问,不悄悄换掉用户正在看的内容(与 macOS 一致)。
    fn present_external_change(self: &Rc<Self>, state: &Rc<TabState>, path: PathBuf) {
        state.external_change_ui.set(ExternalChangeUi::Asking);
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let dirty = state.document.borrow().dirty;
        let body = if dirty {
            self.tr_fmt("%@ 已被其他程序修改。重新加载将丢失当前未保存的更改。", &[&name])
        } else {
            self.tr_fmt("%@ 已被其他程序修改，是否重新加载？", &[&name])
        };
        let dialog = adw::MessageDialog::builder()
            .heading(self.tr_text("文件已在外部修改"))
            .body(body)
            .transient_for(&self.window)
            .modal(true)
            .build();
        dialog.add_response("reload", &self.tr_text("重新加载"));
        dialog.add_response("ignore", &self.tr_text("忽略"));
        dialog.set_close_response("ignore");
        *state.external_change_dialog.borrow_mut() = Some(dialog.clone());
        let this = self.clone();
        let state_for_dialog = state.clone();
        dialog.connect_response(None, move |dialog, response| {
            dialog.close();
            // 这个框已经不算数了(被保存冲突的对话框取代):什么都不做,「忽略」也不算——
            // 冲突对话框自己会处理。
            if state_for_dialog.external_change_ui.get() != ExternalChangeUi::Asking {
                return;
            }
            state_for_dialog.external_change_ui.set(ExternalChangeUi::Idle);
            // 对话框开着的时候标签可能已经关了:那就什么都不做。
            if !this.tab_is_open(&state_for_dialog) {
                return;
            }
            if response == "reload" {
                this.reload_after_conflict(&state_for_dialog);
            } else {
                // 忽略:把磁盘上现在这一份当作基线,之后不再为同一个变化追问。
                let path = state_for_dialog.document.borrow().path.clone();
                if let Some(path) = path {
                    if let Ok(current) = read_document(&path) {
                        state_for_dialog.document.borrow_mut().disk = current;
                    }
                }
            }
        });
        dialog.present();
    }

    /// 冲突时选了「重新加载」,或外部修改之后选了「重新加载」:丢掉当前内容,把磁盘上
    /// 现在的这一份载入编辑器。
    fn reload_after_conflict(self: &Rc<Self>, state: &Rc<TabState>) {
        let path = state.document.borrow().path.clone();
        let Some(path) = path else { return };
        // 读盘是异步的:读完、更新基线之前,别再为同一个变化问一次。
        state.external_change_ui.set(ExternalChangeUi::Reloading);
        let this = self.clone();
        let state = state.clone();
        glib::spawn_future_local(async move {
            let path_for_task = path.clone();
            let snapshot = gio::spawn_blocking(move || read_document(&path_for_task)).await;
            let Ok(Ok(snapshot)) = snapshot else {
                state.external_change_ui.set(ExternalChangeUi::Idle);
                this.set_status(&this.tr_text("外部文件读取失败"));
                this.after_save_attempt(&state, false);
                return;
            };
            // 磁盘上这一份可能是别的程序按另一种编码存的(比如另存成了 GBK):按它实际
            // 的编码读,不沿用文档原来的。
            let encoding = EncodingDecision::from_detection(&detect(&snapshot.bytes));
            let markdown = encoding.encoding.decode(&snapshot.bytes).0.into_owned();
            {
                let mut document = state.document.borrow_mut();
                document.encoding = encoding;
                document.disk = snapshot;
                document.dirty = false;
                document.pending_save = false;
                document.save_as_path = None;
            }
            // 基线已经更新:之后的检查拿新基线比,自己的这次载入不会再引出追问。
            state.external_change_ui.set(ExternalChangeUi::Idle);
            state.noted_external_change.set(None);
            this.refresh_status_bar_content(&state);
            this.update_tab_title(&state);
            let document_id = state.document.borrow().document_id.clone();
            let payload = serde_json::json!({
                "markdown": markdown,
                "documentType": state.document.borrow().document_type,
                "readOnly": state.document.borrow().read_only.read_only,
                "initialDirty": false,
                "scrollTop": 0,
                "restoreViewState": true,
            });
            // 这句要等载入完成的回报到了再说,否则会被「已加载」盖掉。
            *state.status_after_load.borrow_mut() = Some(this.tr_text("已重新加载外部更改"));
            state.webview.post_to_editor(&HostMessage::load_document(&document_id, payload));
        });
    }

    fn save_as_name(&self, doc: &TabDocument) -> String {
        doc.path.as_deref().and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tr_text(if doc.document_type == "plainText" { "未命名.txt" } else { "未命名.md" }))
    }

    /// 用现成的内容另存为:不再向内核要快照(冲突时的「另存为」,内容就在手里)。
    fn save_bytes_as(self: &Rc<Self>, state: &Rc<TabState>, document_id: String, revision: i64, bytes: Vec<u8>, markdown: String) {
        let dialog = gtk::FileDialog::new();
        let initial_name = self.save_as_name(&state.document.borrow());
        dialog.set_initial_name(Some(&initial_name));
        let this = self.clone();
        let state = state.clone();
        dialog.save(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            let Some(path) = result.ok().and_then(|file| file.path()) else {
                this.after_save_attempt(&state, false);
                return;
            };
            if !this.tab_is_open(&state) || state.document.borrow().document_id != document_id {
                this.after_save_attempt(&state, false);
                return;
            }
            if state.document.borrow().path.as_deref().is_some_and(|old| crate::documents::conflict::same_file(old, &path)) {
                this.set_status(&this.tr_text("文件已在外部修改"));
                this.after_save_attempt(&state, false);
                return;
            }
            if this.has_open_document(&path) {
                this.set_status(&this.tr_text("目标文件已打开，请另选保存位置"));
                this.after_save_attempt(&state, false);
                return;
            }
            match write_document_as(&path, &bytes) {
                Ok(()) => {
                    this.finish_save(&state, &path, &document_id, revision, &markdown);
                    this.after_save_attempt(&state, true);
                }
                Err(err) => {
                    this.set_status(&this.tr_fmt("保存失败：%@", &[&err.to_string()]));
                    this.after_save_attempt(&state, false);
                }
            }
        });
    }

    /// 标签还开着。
    fn tab_is_open(&self, state: &Rc<TabState>) -> bool {
        self.tab_states.borrow().iter().any(|tab| Rc::ptr_eq(tab, state))
    }


    fn save_tab(self: &Rc<Self>, state: &Rc<TabState>) {
        if state.document.borrow().path.is_none() || state.document.borrow().read_only.read_only {
            self.run_save_as_dialog(state);
            return;
        }
        self.request_save(state, None);
    }

    fn request_save(self: &Rc<Self>, state: &Rc<TabState>, destination: Option<PathBuf>) {
        if state.document.borrow().pending_save {
            return;
        }
        state.document.borrow_mut().save_as_path = destination;
        state.document.borrow_mut().pending_save = true;
        let document_id = state.document.borrow().document_id.clone();
        state
            .webview
            .post_to_editor(&HostMessage::request_snapshot(&document_id, 0, "save"));
        // 关窗确认在等这次保存:页面卡住、回包不来的话 after_save_attempt 永远不到,
        // 关窗会一直卡在「正在问」上。到点中止关窗,窗口留着,修改不丢。
        if self.close_save_next.borrow().is_some() {
            let weak = Rc::downgrade(self);
            let watchdog = gtk::glib::timeout_add_local(std::time::Duration::from_millis(CLOSE_SAVE_TIMEOUT_MS), move || {
                if let Some(window) = weak.upgrade() {
                    log::warn!("[close] the save requested by the close prompt did not report back; keeping the window");
                    // 源到点自己就结束了:先把它的 id 撤掉,免得收尾时再 remove 一次。
                    *window.close_save_watchdog.borrow_mut() = None;
                    window.close_prompts_cancelled();
                }
                gtk::glib::ControlFlow::Break
            });
            *self.close_save_watchdog.borrow_mut() = Some(watchdog);
        }
    }

    fn run_save_as_dialog(self: &Rc<Self>, state: &Rc<TabState>) {
        let dialog = gtk::FileDialog::new();
        let initial_name = self.save_as_name(&state.document.borrow());
        dialog.set_initial_name(Some(&initial_name));
        let this = self.clone();
        let state = state.clone();
        // 保存框会抢编辑器的键盘焦点:先布防选区看护,关闭时收防并把焦点交还给编辑器。
        // 看护落在弹出的那一刻的活动标签上,不一定是要另存为的那个(标签的右键菜单可以
        // 对别的标签另存为),这正是该护着的选区所在。
        let guard = this.selection_guard();
        (guard.arm)();
        dialog.save(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            guard.close(&this.window);
            let Some(path) = result.ok().and_then(|file| file.path()) else {
                if state.close_after_save.replace(false) {
                    state.webview.widget().set_sensitive(true);
                }
                state.read_only_after_save.set(false);
                // 没选位置就是没保存:等着这次保存结果的关窗确认到此中止,窗口留着。
                this.save_did_not_happen(&state);
                return;
            };
            if !this.tab_is_open(&state) {
                this.after_save_attempt(&state, false);
                return;
            }
            let own = {
                let doc = state.document.borrow();
                matches!(crate::documents::conflict::save_target(doc.path.as_deref(), &path, &doc.disk),
                    crate::documents::conflict::SaveTarget::Own { .. })
            };
            if own && state.document.borrow().read_only.read_only {
                this.set_status(&this.tr_text("只读文档只能另存为不同的文件"));
                this.after_save_attempt(&state, false);
                return;
            }
            this.request_save(&state, (!own).then_some(path));
        });
    }

    fn run_open_dialog(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::new();
        let this = self.clone();
        dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    this.open_preferred_document(&path);
                }
            }
        });
    }

    fn dismiss_context_menu(&self) {
        let menu = self.active_context_menu.borrow().clone();
        if let Some(menu) = menu {
            menu.close();
        }
    }

    /// 右键菜单与块句柄菜单:结构由 ui::context_menu::build 按命令状态算出,
    /// 这里只负责定位、弹出、把点击的命令分派出去,以及在菜单关闭时结束内核的右键会话。
    fn show_context_menu(self: &Rc<Self>, state: &Rc<TabState>, message: &EditorMessage) {
        if !state.page.is_selected() {
            return;
        }
        let (x, y) = (
            message.payload.as_ref().and_then(|p| p.get("clientX")).and_then(|v| v.as_f64()).unwrap_or(0.0),
            message.payload.as_ref().and_then(|p| p.get("clientY")).and_then(|v| v.as_f64()).unwrap_or(0.0),
        );
        let read_only = message
            .payload
            .as_ref()
            .and_then(|p| p.get("readOnly"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // 菜单挂在 WebView 上,位置用 WebView 的本地坐标(考虑缩放)。收起时 GTK 把键盘焦点
        // 交还给父控件,也就是编辑器;挂在窗口上焦点会落到窗口里第一个可聚焦的控件。
        let zoom = state.zoom.get();
        let rect = gdk::Rectangle::new((x * zoom) as i32, (y * zoom) as i32, 1, 1);

        // 剪贴板里有能粘贴的东西(文件、图片、文本或 HTML)才算有内容。
        let clipboard_has_content = clipboard_kinds(&self.window.clipboard()).has_content();
        let mut entries = context_menu::build(&state.command_state.borrow(), &self.lang(), clipboard_has_content, read_only);
        let common = context_menu::prepend_formats(
            &mut entries, &state.command_state.borrow(), &self.lang(), read_only, self.settings.borrow().inline_common_actions,
        );

        let shortcuts = crate::app::shortcuts(&self.settings.borrow());
        context_menu::set_shortcuts(&mut entries, &|command| shortcuts.accel_for(command));

        // 消息多播会让本函数在一次右键里被调用多次:弹新前关旧,只留一个。
        // 先从字段里取走再关:旧菜单的关闭回调只认「窗口记着的那个菜单」,
        // 不会把内核正在进行的右键会话提前结束。
        if let Some(old) = self.active_context_menu.take() {
            old.close();
        }
        let window = Rc::downgrade(self);
        let on_command: Rc<dyn Fn(&str)> = Rc::new(move |command: &str| {
            if let Some(window) = window.upgrade() {
                // GTK 4.14 的嵌套菜单在 closed 后才归还焦点。等菜单摘除，
                // 再让地址框记住编辑器作为关闭时的焦点目标。
                if command == "insertImageFromUrl" {
                    let Some(tab) = window.active_tab() else { return };
                    gtk::glib::idle_add_local_once(move || {
                        if window.active_tab().is_some_and(|active| Rc::ptr_eq(&active, &tab))
                            && window.window.visible_dialog().is_none()
                        {
                            tab.webview.widget().grab_focus();
                            window.dispatch_command("insertImageFromUrl");
                        }
                    });
                    return;
                }
                window.dispatch_command(command);
            }
        });
        let session_id = message.payload.as_ref().and_then(|p| p.get("menuSessionId")).cloned();
        let closed_state = state.clone();
        let window = Rc::downgrade(self);
        let on_closed: Rc<dyn Fn(&context_menu::OpenMenu)> = Rc::new(move |menu| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let is_active =
                window.active_context_menu.borrow().as_ref().is_some_and(|active| active.is_same(menu));
            if !is_active {
                return;
            }
            *window.active_context_menu.borrow_mut() = None;
            // 菜单关了:告诉内核右键会话结束,它才会收掉页面内的快捷格式条并恢复
            // 右键前保存的选区(对齐 macOS menuDidClose → endContextMenu)。
            // 菜单命令先于这条到达内核,内核的命令路径已经把选区用在该用的地方。
            let document_id = closed_state.document.borrow().document_id.clone();
            closed_state.webview.post_to_editor(&HostMessage::command(
                &document_id,
                0,
                serde_json::json!({ "command": "endContextMenu", "menuSessionId": session_id }),
            ));
        });
        let open = context_menu::present(state.webview.widget(), &entries, common, &rect, on_command, on_closed);
        *self.active_context_menu.borrow_mut() = Some(open);
    }

    fn adjust_zoom(self: &Rc<Self>, state: &Rc<TabState>, delta_y: f64) {
        let current = state.zoom.get();
        let next = if delta_y < 0.0 { current * 1.1 } else { current / 1.1 };
        let clamped = next.clamp(0.3, 3.0);
        state.zoom.set(clamped);
        state.webview.set_zoom_level(clamped);
        self.refresh_status_bar_content(state);
        let percent = format!("{:.0}", clamped * 100.0);
        self.set_status(&self.tr_fmt("缩放 %d%%", &[&percent]));
    }

    fn update_status_from_editor(self: &Rc<Self>, state: &Rc<TabState>, message: &EditorMessage) {
        let payload = message.payload.clone().unwrap_or_default();
        // 缓存供统计对话框读取。
        *state.last_editor_status.borrow_mut() = Some(payload);
        if state.page.is_selected() {
            self.render_editor_status(state);
            self.refresh_status_bar_content(state);
        }
    }

    fn render_editor_status(&self, state: &TabState) {
        let status = state.last_editor_status.borrow();
        let Some(payload) = status.as_ref() else {
            self.character_count_button.borrow().set_label("");
            self.block_type_label.borrow().set_text("");
            self.position_label.borrow().set_text("");
            return;
        };
        let character_count = payload
            .get("characterCount")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let line = payload.get("line").and_then(|v| v.as_i64()).unwrap_or(0);
        let column = payload.get("column").and_then(|v| v.as_i64()).unwrap_or(0);
        let block_type = payload
            .get("blockType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        self.character_count_button
            .borrow()
            .set_label(&self.tr_fmt("%d 字符", &[&character_count]));
        self.block_type_label
            .borrow()
            .set_text(&block_type_display_name(&self.lang(), block_type));
        self.position_label
            .borrow()
            .set_text(&self.tr_fmt("行 %d 列 %d", &[&line, &column]));
    }

    /// 文档统计对话框(对齐 macOS showStatistics 的字段)。
    fn show_statistics_dialog(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let Some(stats) = state.last_editor_status.borrow().clone() else {
            self.set_status(&self.tr_text("尚未加载编辑器状态"));
            return;
        };
        let field = |key: &str| -> i64 {
            stats
                .get(key)
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
        };
        let dialog = gtk::Dialog::builder()
            .title(self.tr_text("文档统计"))
            .transient_for(&self.window)
            .modal(true)
            .default_width(320)
            .build();
        dialog.add_button(&self.tr_text("关闭"), gtk::ResponseType::Close);
        let area = dialog.content_area();
        let grid = gtk::Grid::new();
        grid.set_row_spacing(8);
        grid.set_column_spacing(16);
        grid.set_margin_top(12);
        grid.set_margin_bottom(12);
        grid.set_margin_start(16);
        grid.set_margin_end(16);
        let rows = [
            ("字符数", field("characterCount")),
            ("总字符数", field("totalCharacterCount")),
            ("非空白字符数", field("nonWhitespaceCharacterCount")),
            ("西文单词数", field("westernWordCount")),
            ("CJK 字符数", field("cjkCharacterCount")),
            ("段落数", field("paragraphCount")),
            ("代码行数", field("codeLineCount")),
            ("公式数", field("formulaCount")),
            ("已选字符数", field("selectedCharacterCount")),
        ];
        for (index, (name, value)) in rows.iter().enumerate() {
            let name_label = gtk::Label::builder().halign(gtk::Align::Start).build();
            name_label.set_text(&self.tr_text(name));
            let value_label = gtk::Label::builder().halign(gtk::Align::Start).build();
            value_label.set_text(&value.to_string());
            grid.attach(&name_label, 0, index as i32, 1, 1);
            grid.attach(&value_label, 1, index as i32, 1, 1);
        }
        area.append(&grid);
        dialog.connect_response(move |dialog, _response| {
            dialog.close();
        });
        dialog.present();
    }

    /// 显示查找面板;回车发 findText(query\tcase\twhole)。
    fn find_workspace_query(self: &Rc<Self>, query: &str) {
        self.show_find_bar(false);
        self.find_case.set_active(false);
        self.find_whole.set_active(false);
        if self.find_entry.text() == query {
            self.refind();
        } else {
            self.find_entry.set_text(query);
        }
    }

    fn show_find_bar(self: &Rc<Self>, replace: bool) {
        self.find_bar.set_search_mode(true);
        self.find_replace_toggle.set_active(replace);
        self.find_entry.grab_focus();
        self.find_entry.select_region(0, -1);
    }

    fn send_find_command(self: &Rc<Self>, command: &str) {
        // 回车、上/下一个与选项切换已立即查找，不能再让延迟任务跳到下一项。
        if let Some(old) = self.find_debounce.borrow_mut().take() {
            old.remove();
        }
        let query = self.find_entry.text().to_string();
        let Some(state) = self.active_tab() else { return };
        if matches!(command, "replaceOne" | "replaceAll") && state.document.borrow().read_only.read_only {
            return;
        }
        let document_id = state.document.borrow().document_id.clone();
        let text = match command {
            "findClose" => {
                self.find_count.set_text("");
                String::new()
            }
            "replaceOne" | "replaceAll" => crate::ui::find::replace_text(
                &query,
                &self.find_replace_entry.text(),
                self.find_case.is_active(),
                self.find_whole.is_active(),
            ),
            _ => crate::ui::find::find_text(&query, self.find_case.is_active(), self.find_whole.is_active()),
        };
        if query.is_empty() && !matches!(command, "findClose" | "findText") {
            return;
        }
        state.webview.post_to_editor(&HostMessage::command_with_request(
            &document_id,
            0,
            serde_json::json!({ "command": command, "text": text }),
            None,
        ));
    }

    /// 重新按当前的选项查一次(边输入边查、切标签、改选项都走这里)。
    fn refind(self: &Rc<Self>) {
        self.refresh_replace_sensitivity();
        if !self.find_bar.is_search_mode() { return; }
        if self.find_entry.text().is_empty() {
            self.find_count.set_text("");
        }
        self.send_find_command("findText");
    }

    /// 替换按钮能不能点:要非只读,还要有查询词。查词变化与切换标签时都要刷新。
    fn refresh_replace_sensitivity(self: &Rc<Self>) {
        let read_only = self.active_tab().is_some_and(|state| state.document.borrow().read_only.read_only);
        let enabled = crate::ui::find::replace_enabled(read_only, &self.find_entry.text());
        for button in [&self.find_replace_one, &self.find_replace_all] {
            button.set_sensitive(enabled);
        }
    }

    fn wire_find_bar(
        self: &Rc<Self>,
        find_entry: &gtk::SearchEntry,
        find_next: &gtk::Button,
        find_prev: &gtk::Button,
        find_close: &gtk::Button,
    ) {
        {
            let this = self.clone();
            find_entry.connect_changed(move |_entry| {
                this.refresh_replace_sensitivity();
                if let Some(old) = this.find_debounce.borrow_mut().take() {
                    old.remove();
                }
                if !this.find_bar.is_search_mode() { return; }
                if this.find_entry.text().is_empty() {
                    this.refind();
                    return;
                }
                let this_for_search = this.clone();
                let timeout = glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
                    *this_for_search.find_debounce.borrow_mut() = None;
                    this_for_search.refind();
                    glib::ControlFlow::Break
                });
                *this.find_debounce.borrow_mut() = Some(timeout);
            });
        }
        {
            let this = self.clone();
            find_entry.connect_activate(move |_entry| this.send_find_command("findNext"));
        }
        // Shift+Enter 反向找一个。
        {
            let this = self.clone();
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, modifiers| {
                if key == gtk::gdk::Key::Return && modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                    this.send_find_command("findPrev");
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
            find_entry.add_controller(keys);
        }
        // Esc 关闭查找栏并清掉内核的高亮。
        {
            let this = self.clone();
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    this.close_find_bar();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
            find_entry.add_controller(keys);
        }
        {
            let this = self.clone();
            find_next.connect_clicked(move |_| this.send_find_command("findNext"));
        }
        {
            let this = self.clone();
            find_prev.connect_clicked(move |_| this.send_find_command("findPrev"));
        }
        {
            let this = self.clone();
            find_close.connect_clicked(move |_| this.close_find_bar());
        }
        // 选项与替换。
        for toggle in [&self.find_case, &self.find_whole] {
            let this = self.clone();
            toggle.connect_toggled(move |_| this.refind());
        }
        {
            let this = self.clone();
            let row = self.find_replace_row.clone();
            self.find_replace_toggle.connect_toggled(move |toggle| {
                row.set_visible(toggle.is_active());
                if toggle.is_active() {
                    this.find_replace_entry.grab_focus();
                }
            });
        }
        {
            let this = self.clone();
            self.find_replace_entry.connect_activate(move |_| this.send_find_command("replaceOne"));
        }
        {
            let this = self.clone();
            self.find_replace_one.connect_clicked(move |_| this.send_find_command("replaceOne"));
        }
        {
            let this = self.clone();
            self.find_replace_all.connect_clicked(move |_| this.send_find_command("replaceAll"));
        }
        let this = self.clone();
        self.find_bar.connect_search_mode_enabled_notify(move |bar| {
            if bar.is_search_mode() {
                this.refind();
            } else {
                if let Some(old) = this.find_debounce.borrow_mut().take() {
                    old.remove();
                }
                this.find_count.set_text("");
                this.send_find_command("findClose");
            }
        });
    }

    fn close_find_bar(self: &Rc<Self>) {
        self.find_bar.set_search_mode(false);
    }

    /// 启动工作区 inotify 监视:防抖变更置位标志,主循环 500ms 轮询消费后重扫侧栏
    /// (watcher 回调在 notify 线程,而 Rc<AppWindow> 非 Send,故用原子标志桥接)。
    fn start_workspace_watcher(self: &Rc<Self>, root: &Path) {
        self.queue_application_menu(true);
        *self.workspace_root.borrow_mut() = Some(root.to_path_buf());
        self.watcher.borrow_mut().take();
        let needs_rescan = self.needs_rescan.clone();
        match crate::workspace::watcher::WorkspaceWatcher::new(root, 200, move || {
            needs_rescan.store(true, std::sync::atomic::Ordering::Relaxed);
        }) {
            Ok(watcher) => {
                *self.watcher.borrow_mut() = Some(watcher);
            }
            Err(err) => log::warn!("[workspace] 监视启动失败:{err}"),
        }
    }

    /// 给每个打开的、有路径的文档所在的目录建监视。标签增删、文档另存为或被移动之后调用。
    /// 监视器整体重建(inotify watch 不能增量挂在同一个 Watcher 之外改),文档不多,代价可以忽略。
    fn refresh_document_watcher(self: &Rc<Self>) {
        let paths: Vec<PathBuf> = self
            .tab_states
            .borrow()
            .iter()
            .filter_map(|state| state.document.borrow().path.clone())
            .collect();
        // 还没打开任何文档:不建监视(工作区轮询与它无关)。
        *self.document_watcher.borrow_mut() =
            Some(crate::documents::watch::DocumentWatcher::new(&paths, self.documents_changed.clone()));
    }

    /// 500ms 轮询:文档目录有动静时,逐个标签看磁盘上的文件相对基线变没变
    /// (判断与动作见 check_external_changes)。
    fn poll_external_changes(self: &Rc<Self>) {
        if !self.documents_changed.swap(false, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        self.check_external_changes();
    }

    /// 分配下一个未命名序号并推进窗口计数(对齐 macOS nextUntitledSequence)。
    fn alloc_untitled_sequence(&self) -> u32 {
        let open_max = self
            .tab_states
            .borrow()
            .iter()
            .filter_map(|state| state.document.borrow().untitled_sequence)
            .max();
        let next = crate::documents::untitled::next_sequence(self.untitled_counter.get(), open_max);
        self.untitled_counter.set(next);
        next
    }

    /// 标签显示名:有路径取文件名;未命名文档为「未命名 N」(N 为创建时分配的序号)。
    fn tab_display_name(&self, document: &TabDocument) -> String {
        if let Some(name) = document.path.as_deref().and_then(Path::file_name) {
            return name.to_string_lossy().into_owned();
        }
        let base = self.tr_text("未命名");
        crate::documents::untitled::display_name(&base, document.untitled_sequence)
    }

    fn update_tab_title(self: &Rc<Self>, state: &Rc<TabState>) {
        let document = state.document.borrow();
        let name = self.tab_display_name(&document);
        if state.page.is_selected() {
            self.save_action.set_enabled(menu_policy::is_save_enabled(&self.menu_state_for(state)));
        }
        let marker = if document.dirty { " •" } else { "" };
        // 只读的文档标题后面带「只读」(macOS 是标签上的状态标记)。
        let read_only = if document.read_only.read_only { self.tr_text("只读") } else { String::new() };
        let title = if read_only.is_empty() { format!("{name}{marker}") } else { format!("{name}{marker} · {read_only}") };
        if state.page.title() != title {
            self.queue_application_menu(true);
        }
        state.page.set_title(&title);
        if state.page.is_selected() { self.refresh_tab_mode(); }
    }

    /// 把标签当前的文档目录登记给图片 scheme(相对路径的图片按它解析)。
    /// 文档路径变化的每个点都要调用:建标签、另存为、工作区重命名。
    fn sync_image_root(&self, state: &Rc<TabState>) {
        let document_dir = state.document.borrow().path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        crate::editor::scheme::image_roots().set(state.webview.widget(), document_dir);
    }

    // 只滚动、不编辑时没有保存快照。关闭前取一次实时位置，内核无响应时用缓存。
    fn finish_tab_position(self: &Rc<Self>, state: &Rc<TabState>) {
        if !state.waiting_for_tab_position.replace(false) || !self.tab_is_open(state) { return; }
        let dirty = state.document.borrow().dirty;
        let view = self.tabs.borrow().clone();
        // 等待定位期间若收到编辑回包，重新走保存确认，不能把刚编辑的文档直接关闭。
        if dirty {
            view.close_page_finish(&state.page, false);
            view.close_page(&state.page);
        } else {
            if self.close_queue.borrow().first() == Some(&state.page) {
                self.close_queue.borrow_mut().remove(0);
            }
            view.close_page_finish(&state.page, true);
        }
    }

    // 只在用户确认关闭后取草稿。快照失败时保留原标签，避免用旧正文覆盖最后一次编辑。
    fn finish_draft_close(self: &Rc<Self>, state: &Rc<TabState>, text: Option<&str>) {
        if !state.discarding_draft.replace(false) || !self.tab_is_open(state) { return; }
        let view = self.tabs.borrow().clone();
        let at_head = self.close_queue.borrow().first() == Some(&state.page);
        let Some(text) = text else {
            state.webview.widget().set_sensitive(true);
            view.close_page_finish(&state.page, false);
            state.replacement.take();
            if at_head { self.close_queue.borrow_mut().clear(); }
            return;
        };
        state.document.borrow_mut().recovered_markdown = Some(text.to_owned());
        if at_head { self.close_queue.borrow_mut().remove(0); }
        self.discard_tab(state);
        view.close_page_finish(&state.page, true);
    }

    fn discard_tab(&self, state: &TabState) {
        state.close_after_save.set(false);
        let mut document = state.document.borrow_mut();
        document.dirty = false;
        document.pending_save = false;
        document.save_as_path = None;
        let (_, state_dir) = crate::app::storage_dirs();
        discard_recovery(&state_dir.join("recovery"), &state.recovery_id);
    }

    fn wire_tab_view(self: &Rc<Self>) {
        let this = self.clone();
        self.tabs.borrow().connect_close_page(move |view, page| {
            let matched = this
                .tab_states
                .borrow()
                .iter()
                .find(|s| s.page == *page)
                .cloned();
            let Some(state) = matched else {
                return glib::Propagation::Proceed;
            };
            if state.document.borrow().path.is_some() && !state.startup_cover.is_visible() {
                let id = state.document.borrow().document_id.clone();
                let clean = !state.document.borrow().dirty;
                state.waiting_for_tab_position.set(clean);
                state.webview.post_to_editor(&HostMessage::request_snapshot(&id, 0, "tab-position"));
                // 有修改时，读取位置与保存确认并行，仍由确认框决定是否关页。
                if clean {
                    let weak = Rc::downgrade(&this);
                    glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                        if let Some(window) = weak.upgrade() { window.finish_tab_position(&state); }
                    });
                    return glib::Propagation::Stop;
                }
            }
            // 关一组标签时轮到队首了(见 close_tabs):干净的直接放行,页一移除就接着关下一个。
            let at_queue_head = this.close_queue.borrow().first().is_some_and(|head| head == page);
            if !state.document.borrow().dirty {
                if at_queue_head {
                    this.close_queue.borrow_mut().remove(0);
                }
                return glib::Propagation::Proceed;
            }
            // 脏文档关闭需确认(对齐桌面):保存 / 不保存 / 取消(未命名文档问「保存… / 删除」)。
            // 确认框见 ask_disposition;这里只管选中之后怎么关。
            let this = this.clone();
            let view = view.clone();
            let name = this.tab_display_name(&state.document.borrow());
            let (dirty, has_file) = {
                let document = state.document.borrow();
                (document.dirty, document.path.is_some())
            };
            let closing = state.clone();
            let writable = !state.document.borrow().read_only.read_only;
            let decision = super::disposition::decision_for_close(dirty, has_file, writable, this.settings.borrow().auto_save_enabled);
            if decision == super::disposition::Decision::AutoSave {
                // 先解除这次关闭请求，保存成功后才能再次请求关闭。
                view.close_page_finish(&closing.page, false);
                closing.close_after_save.set(true);
                closing.webview.widget().set_sensitive(false);
                this.save_tab(&closing);
                return glib::Propagation::Stop;
            }
            this.ask_disposition(decision, &name, move |this, response| {
                match response {
                    "save" => {
                        // 保存成功后再关闭。先解除原请求，保存期间仍可重试关闭。
                        // 排在关闭队列里时它留在队首:保存成功后会再次请求关闭,那时文档已经
                        // 干净,走的是上面直接放行的那条,页移除后接着关下一个。
                        view.close_page_finish(&closing.page, false);
                        closing.close_after_save.set(true);
                        closing.webview.widget().set_sensitive(false);
                        this.save_tab(&closing);
                    }
                    "discard" => {
                        if closing.document.borrow().path.is_none() && !closing.startup_cover.is_visible() {
                            closing.discarding_draft.set(true);
                            closing.webview.widget().set_sensitive(false);
                            let id = closing.document.borrow().document_id.clone();
                            closing.webview.post_to_editor(&HostMessage::request_snapshot(&id, 0, "close-draft"));
                            let weak = Rc::downgrade(this);
                            let tab = Rc::downgrade(&closing);
                            glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
                                if let (Some(window), Some(tab)) = (weak.upgrade(), tab.upgrade()) {
                                    window.finish_draft_close(&tab, None);
                                }
                            });
                            return;
                        }
                        this.discard_tab(&closing);
                        if at_queue_head {
                            this.close_queue.borrow_mut().remove(0);
                        }
                        view.close_page_finish(&closing.page, true);
                    }
                    _ => {
                        if closing.close_after_save.replace(false) {
                            closing.webview.widget().set_sensitive(true);
                        }
                        view.close_page_finish(&closing.page, false);
                        closing.replacement.take();
                        // 取消:这一批到此为止,排在前面的已经关了,后面的留着。
                        if at_queue_head {
                            this.close_queue.borrow_mut().clear();
                        }
                    }
                }
            });
            glib::Propagation::Stop
        });

        // 页面移除(确认关闭/正常关闭):取消恢复定时器并从标签表摘除。
        {
            let this = self.clone();
            self.tabs.borrow().connect_page_detached(move |_view, page, _position| {
                let matched = this
                    .tab_states
                    .borrow()
                    .iter()
                    .find(|s| s.page == *page)
                    .cloned();
                if let Some(state) = matched {
                    if let Some(sender) = state.replacement.take() {
                        let _ = sender.send(());
                    }
                    // 标签已移除:撤掉图片目录的登记,免得原生指针被新 WebView 复用后指到旧目录。
                    crate::editor::scheme::image_roots().remove(state.webview.widget());
                    if state.startup_cover.is_visible() && !state.document.borrow().pending_save {
                        state.webview.widget().stop_loading();
                    }
                    if let Some(source) = state.recovery_source.borrow_mut().take() {
                        source.remove();
                    }
                    // 还在等重启的快照:标签都要没了,别让看门狗到期时报一句没人看的「重启失败」。
                    if let Some(watchdog) = state.restart_watchdog.borrow_mut().take() {
                        watchdog.remove();
                    }
                    // 窗口正在等这个标签的关窗快照:标签没了,回包不会来了。
                    if this.close_snapshots.get() > 0 {
                        this.close_snapshots.set(this.close_snapshots.get() - 1);
                    }
                    // 真的关掉了才记路径,供「重新打开关闭的标签」(最多留 20 个)。记在这里而不是
                    // 发起关闭的地方:关闭被取消的标签不会走到这一步,不会留下打不开的记录。
                    let record = {
                        let document = state.document.borrow();
                        let viewport = state.viewport.borrow();
                        crate::data::session::ClosedTab {
                            path: document.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                            untitled_sequence: document.untitled_sequence,
                            save_format: document.path.is_none().then(|| document.save_format()),
                            draft: document.path.is_none().then(|| document.recovered_markdown.as_deref().map(Rc::from)).flatten(),
                            read_only: document.read_only.read_only,
                            scroll_top: viewport.scroll_top,
                            source_mode: state.source_mode.get(),
                            reading_anchor: viewport.reading_anchor.clone(),
                            visual_selection: viewport.visual_selection,
                            source_selection: viewport.source_selection,
                        }
                    };
                    {
                        let history = std::mem::take(&mut *this.closed_tabs.borrow_mut());
                        *this.closed_tabs.borrow_mut() = crate::data::session::push_closed_tab(history, &record);
                    }
                    this.tab_states
                        .borrow_mut()
                        .retain(|candidate| !Rc::ptr_eq(candidate, &state));
                    this.refresh_document_watcher();
                }
                // 这一页移除了:关一组标签时轮到下一个。
                this.close_next();
            });
        }
    }

    /// 状态栏接线:侧栏切换/统计对话框/编码/换行/模式/缩放菜单与可见性。
    fn wire_status_bar(self: &Rc<Self>) {
        // 侧栏切换按钮。
        {
            let this = self.clone();
            self.sidebar_toggle_button
                .borrow()
                .connect_clicked(move |_| this.animate_sidebar_toggle());
        }

        // 字符数按钮 → 文档统计对话框。
        {
            let this = self.clone();
            self.character_count_button
                .borrow()
                .connect_clicked(move |_| this.show_statistics_dialog());
        }

        let window = Rc::downgrade(self);
        install_status_choice_menu(
            &self.encoding_button.borrow(),
            ENCODING_CHOICES,
            None,
            true,
            move |value| {
                let Some(window) = window.upgrade() else { return };
                // 菜单选项是 `'static` 的字面量:找回它本身,文档要留着这个名字。
                let Some(choice) = ENCODING_CHOICES.iter().find(|choice| **choice == value) else { return };
                window.reload_active_tab_with_encoding(choice);
            },
        );
        let window = Rc::downgrade(self);
        install_status_choice_menu(
            &self.newline_button.borrow(), &["LF", "CRLF"], None, false,
            move |value| {
                if let Some(window) = window.upgrade() {
                    window.set_active_tab_newline(value);
                }
            },
        );
        let window = Rc::downgrade(self);
        self.mode_button.borrow().connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                window.send_command_to_active("toggleSourceMode");
            }
        });
        let window = Rc::downgrade(self);
        install_status_choice_menu(
            &self.zoom_button.borrow(),
            &["50%", "75%", "90%", "100%", "110%", "125%", "150%", "175%", "200%"],
            // 菜单只在创建时装配一次,标签按窗口当时的语言取。
            Some((tr_text(&self.lang(), "重置为100%"), "100%")),
            true,
            move |value| {
                if let (Some(window), Ok(percent)) =
                    (window.upgrade(), value.trim_end_matches('%').parse())
                {
                    window.set_active_tab_zoom(percent);
                }
            },
        );

        let window = Rc::downgrade(self);
        self.tabs.borrow().connect_selected_page_notify(move |view| {
            if let Some(window) = window.upgrade() {
            if let Some(page) = view.selected_page() {
                window.save_before_tab_switch(&page);
            }
                window.dismiss_context_menu();
                window.refresh_selected_tab_ui();
                window.refresh_replace_sensitivity();
                if window.find_bar.is_search_mode() && !window.find_entry.text().is_empty() {
                    let this = window.clone();
                    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || this.refind());
                }
            }
        });
        self.refresh_selected_tab_ui();

        // 拖拽分隔条 → 钳制最大宽度 + 记忆宽度到设置(关闭时统一写盘)。
        // 最小宽度由 Paned 自己守住(见 set_shrink_start_child);这里只管上限:
        // 侧栏再宽也不能把编辑器挤到最小宽度以下。
        {
            let window = Rc::downgrade(self);
            self.paned.connect_position_notify(move |paned| {
                let Some(window) = window.upgrade() else { return };
                // 折叠/展开动画的中间帧、以及已收起的隐藏态,不钳制也不保存。
                if paned.width() <= 0 || window.sidebar_animation.borrow().is_some() || paned.position() == 0 {
                    return;
                }
                let position = paned.position();
                let clamped = window.clamp_sidebar_width(position);
                if position != clamped {
                    paned.set_position(clamped);
                    return;
                }
                window.sidebar_width_memory.set(position);
                window.settings.borrow_mut().sidebar_width = position;
            });
        }
    }

    /// 某个标签的菜单现状,把它当作活动标签:主菜单对活动标签采,标签的右键菜单对被右键的
    /// 那个采,两边用同一组规则(ui::menu_policy)。
    fn menu_state_for(&self, state: &Rc<TabState>) -> menu_policy::MenuState {
        let document = state.document.borrow();
        // 文档有没有内容:内核报的字数(含未保存的修改)。状态还没到时按「有」处理,
        // 宁可让「复制文件内容」可点,也不要在刚打开时置灰。
        let has_content = state
            .last_editor_status
            .borrow()
            .as_ref()
            .and_then(|status| status.get("characterCount"))
            .and_then(serde_json::Value::as_i64)
            .is_none_or(|count| count > 0);
        menu_policy::MenuState {
            has_document: true,
            tab_count: self.tabs.borrow().n_pages() as usize,
            has_closed_tabs: !self.closed_tabs.borrow().is_empty(),
            has_workspace: self.workspace_root.borrow().is_some(),
            active_path: document.path.clone(),
            is_dirty: document.dirty,
            is_read_only: document.read_only.read_only,
            has_content,
            // 只看这一个标签;窗口范围的「保存全部」由调用方换上。
            has_savable_target: menu_policy::tab_is_savable(document.dirty, document.read_only.read_only),
            workspace_root: self.workspace_root.borrow().clone(),
            zoom_percent: menu_policy::zoom_percent_of(state.zoom.get()),
        }
    }

    /// 此刻窗口与活动标签的现状,重建主菜单时判定每个命令可不可点、勾不勾选的依据
    /// (见 ui::menu_model)。返回自有数据:调用方先接住它,再借给 MenuContext。
    fn collect_menu_snapshot(self: &Rc<Self>) -> (menu_policy::MenuState, Option<crate::bridge::command_state::CommandState>, menu_model::HostToggles) {
        let active = self.active_tab();
        let tab_count = self.tabs.borrow().n_pages() as usize;
        // 窗口里有需要保存的标签(「保存全部」的前提):有未保存的修改,且不是只读的。
        let has_savable_target = self.tab_states.borrow().iter().any(|state| {
            let document = state.document.borrow();
            menu_policy::tab_is_savable(document.dirty, document.read_only.read_only)
        });
        let (document, kernel) = match &active {
            // 「保存全部」看的是整个窗口:这里换成窗口范围的那个判断。
            Some(state) => {
                let snapshot = menu_policy::MenuState { has_savable_target, ..self.menu_state_for(state) };
                (snapshot, Some(state.command_state.borrow().clone()))
            }
            None => (
                menu_policy::MenuState {
                    has_document: false,
                    tab_count,
                    has_closed_tabs: !self.closed_tabs.borrow().is_empty(),
                    has_workspace: self.workspace_root.borrow().is_some(),
                    has_savable_target,
                    ..menu_policy::MenuState::default()
                },
                None,
            ),
        };
        let host = menu_model::HostToggles {
            sidebar_visible: self.paned.position() > 0,
            status_bar_visible: self.status_bar.is_visible(),
            menu_bar_visible: self.settings.borrow().menu_bar_visible,
            fullscreen: self.window.is_fullscreen(),
            sidebar_page: self.sidebar.current_page(),
            workspace_list_mode: self.sidebar.list_mode(),
            outline_detached: self.sidebar.outline_detached(),
            minimal_mode: self.minimal_mode.get(),
            editor_focus_mode: self.focus_mode.get(),
            typewriter_mode: self.typewriter_mode.get(),
            clipboard_has_content: clipboard_kinds(&self.window.clipboard()).has_content(),
        };
        (document, kernel, host)
    }

    /// 主菜单里某个命令的动作(`win.menu-<id>`),没有就建一个。菜单项都指向这里,
    /// 而不是共用的 `win.command::<id>`:可点与否只能落在动作的 enabled 上,每个菜单
    /// 条目要有自己的动作才能各自置灰。按下之后与快捷键走同一个入口(dispatch_command)。
    ///
    /// 开关型命令(menu_model::TOGGLE_COMMANDS)建布尔有状态的动作,条目不带 target:
    /// GTK 按动作的形态画条目——不带 target 的布尔状态画成勾,带 target 的画成单选点
    /// (在 GTK 4.14 与 4.22 上实测)。动作状态为 true 时打勾。按下时内核(或宿主开关)
    /// 自己翻转,新的状态随 commandStateChanged 回来,再由 refresh_menu_actions 写进动作。
    ///
    /// 子菜单的父项(menu_model::SUBMENU_PARENTS)只管可不可点,不接处理:点父项是展开
    /// 子菜单,GTK 会顺带触发它的动作,没人听就是了。
    fn menu_action(self: &Rc<Self>, command: &str) -> gio::SimpleAction {
        if let Some(action) = self.menu_actions.borrow().get(command) {
            return action.clone();
        }
        let name = format!("menu-{command}");
        let action = if menu_model::is_toggle(command) {
            gio::SimpleAction::new_stateful(&name, None, &false.to_variant())
        } else {
            gio::SimpleAction::new(&name, None)
        };
        if !menu_model::is_submenu_parent(command) {
            // 点条目激活动作:普通动作与有状态的动作都发 activate(接了处理函数,GIO 就不会
            // 自作主张去翻转状态)。处理一样——执行命令,状态由命令执行后的结果决定。
            let owned = command.to_string();
            let this = self.clone();
            action.connect_activate(move |_, _| this.dispatch_command(&owned));
        }
        self.window.add_action(&action);
        self.menu_actions.borrow_mut().insert(command.to_string(), action.clone());
        action
    }

    /// 专用动作(window.rs install_actions 里注册的那些)对应的菜单命令。
    /// 菜单上有它们的条目,可点与否同样要按规则刷新。
    const DEDICATED_MENU_ACTIONS: &[(&str, &str)] = &[
        ("newMarkdown", "new"),
        ("newPlainText", "newPlainText"),
        ("open", "open"),
        ("openFolder", "openFolder"),
        ("save", "save"),
        ("saveAs", "saveAs"),
        ("export", "export"),
        ("print", "print"),
    ];

    /// 按此刻的现状刷新主菜单每个动作的可点与勾选(菜单模型重建之前调用)。
    /// 开关型的勾选:有状态动作的状态写到 true 时,模型里 `win.menu-<id>` 的条目才打勾。
    fn refresh_menu_actions(self: &Rc<Self>) {
        let (state, kernel, host) = self.collect_menu_snapshot();
        let context = menu_model::MenuContext { state: &state, kernel: kernel.as_ref(), host };
        let actions: Vec<(String, gio::SimpleAction)> = self
            .menu_actions
            .borrow()
            .iter()
            .map(|(command, action)| (command.clone(), action.clone()))
            .collect();
        for (command, action) in actions {
            action.set_enabled(menu_model::availability(&command, &context));
            if menu_model::is_toggle(&command) {
                // set_state 只改状态,不发 change_state 信号——发信号会触发命令本身。
                action.set_state(&menu_model::checked(&command, &context).to_variant());
            }
        }
        for (name, command) in Self::DEDICATED_MENU_ACTIONS {
            if let Some(action) = self.window.lookup_action(name).and_then(|action| action.downcast::<gio::SimpleAction>().ok()) {
                action.set_enabled(menu_model::availability(command, &context));
            }
        }
    }

    /// 注册纯内核命令的统一入口(win.command::<id>):command_router 按桌面
    /// 路由表分派,Passthrough 直达内核,Host 走 dispatch_host_command。
    fn install_command_action(self: &Rc<Self>) {
        let this = self.clone();
        let command_action = gio::SimpleAction::new("command", Some(glib::VariantTy::STRING));
        command_action.connect_activate(move |_, parameter| {
            let command = parameter.and_then(|v| v.str()).unwrap_or("");
            if !command.is_empty() {
                this.dispatch_command(command);
            }
        });
        self.window.add_action(&command_action);
    }

    /// 按当前标签和设置刷新状态栏各控件可见性。
    fn refresh_status_bar_visibility(self: &Rc<Self>) {
        let has_document = self.tabs.borrow().selected_page().is_some();
        let bar = &self.settings.borrow().status_bar;
        self.sidebar_toggle_button
            .borrow()
            .set_visible(bar.sidebar_toggle_visible);
        self.status_text.borrow().set_visible(
            bar.command_status_visible && bar.command_display_mode != StatusBarCommandDisplayMode::Hidden,
        );
        self.character_count_button
            .borrow()
            .set_visible(has_document && bar.word_count_visible);
        self.block_type_label
            .borrow()
            .set_visible(has_document && bar.block_type_visible);
        self.position_label.borrow().set_visible(has_document && bar.position_visible);
        self.encoding_button.borrow().set_visible(has_document && bar.encoding_visible);
        self.newline_button.borrow().set_visible(has_document && bar.new_line_visible);
        self.mode_button.borrow().set_visible(has_document && bar.mode_toggle_visible);
        self.zoom_button.borrow().set_visible(has_document && bar.zoom_visible);
    }

    /// 状态栏的编码菜单选了一项(对齐 macOS 的三选一)。
    /// 未保存的文档没有磁盘内容可读,只能转换;有文件的问用户:
    /// 「按此编码重新打开」(丢掉当前内容,从磁盘重读)、「转换并保存为此编码」(把当前内容
    /// 按新编码写盘)、「取消」。
    fn reload_active_tab_with_encoding(self: &Rc<Self>, label: &'static str) {
        let Some(state) = self.active_tab() else { return };
        // US-ASCII、GB2312 认的是菜单上的名字,不是解析出来的编码对象。
        let Some(target) = EncodingDecision::from_menu_choice(label) else { return };
        // 只读文档只许看,不许换编码(对齐 macOS 的 rejectReadOnly)。
        if state.document.borrow().read_only.read_only {
            return;
        }
        let (current, path) = {
            let document = state.document.borrow();
            (document.encoding, document.path.clone())
        };
        // 按界面上的名字比:探测成 windows-1252 的文档改选 US-ASCII 是一次真实的切换,
        // 只比编码对象会把它当成「没变化」。
        if target.display_name() == current.display_name() {
            return;
        }
        let Some(path) = path else {
            // 没有文件就没有「重新打开」可言:直接换,第一次保存时按它写。
            // 这是文档的一处改动,置脏(对齐 macOS 的 updateUnsavedDocumentEncoding)。
            state.document.borrow_mut().encoding = target;
            state.document.borrow_mut().dirty = true;
            self.update_tab_title(&state);
            self.refresh_status_bar_content(&state);
            self.set_status(&self.tr_text("已修改"));
            return;
        };
        self.present_encoding_change(&state, path, target);
    }

    /// 「更改文档编码」对话框。有未保存的修改时正文多一句警示:直接读取会丢掉它们。
    fn present_encoding_change(self: &Rc<Self>, state: &Rc<TabState>, path: PathBuf, target: EncodingDecision) {
        let dirty = state.document.borrow().dirty;
        let name = target.display_name();
        let body = if dirty {
            self.tr_fmt("请选择直接使用 %@ 重新读取磁盘文件，或将当前编辑内容转换并保存为该编码。直接读取会丢弃当前未保存的修改。", &[&name])
        } else {
            self.tr_fmt("请选择直接使用 %@ 重新读取磁盘文件，或将当前编辑内容转换并保存为该编码。", &[&name])
        };
        let dialog = adw::MessageDialog::builder()
            .heading(self.tr_text("更改文档编码"))
            .body(body)
            .transient_for(&self.window)
            .modal(true)
            .build();
        dialog.add_response("cancel", &self.tr_text("取消"));
        dialog.add_response("reopen", &self.tr_text("按此编码重新打开"));
        dialog.add_response("convert", &self.tr_text("转换并保存为此编码"));
        dialog.set_close_response("cancel");
        let this = self.clone();
        let state_for_dialog = state.clone();
        dialog.connect_response(None, move |dialog, response| {
            dialog.close();
            // 对话框开着的时候标签可能已经关了:那就什么都不做。
            if !this.tab_is_open(&state_for_dialog) {
                return;
            }
            match response {
                "reopen" => this.reopen_with_encoding(&state_for_dialog, path.clone(), target, false),
                "convert" => this.convert_encoding(&state_for_dialog, target),
                _ => {}
            }
        });
        dialog.present();
    }

    /// 「按此编码重新打开」:丢掉当前内容,从磁盘按目标编码重读。
    /// 可能乱码时(解码出替换字符、或按这个编码写回去与原字节对不上)先再问一次。
    fn reopen_with_encoding(self: &Rc<Self>, state: &Rc<TabState>, path: PathBuf, target: EncodingDecision, allowing_risk: bool) {
        let Some(snapshot) = read_document(&path).ok() else {
            self.set_status(&self.tr_text("无法使用此编码读取文件。"));
            return;
        };
        let (decoded, _, _) = target.encoding.decode(&snapshot.bytes);
        // 乱码风险按磁盘上的原字节判,不看解出来的文字。
        let garbles = target.reload_would_risk_garbling(&snapshot.bytes);
        if garbles && !allowing_risk {
            let name = target.display_name();
            let dialog = adw::MessageDialog::builder()
                .heading(self.tr_text("编码可能导致乱码"))
                .body(self.tr_fmt("使用 %@ 重新加载当前文件可能导致乱码。", &[&name]))
                .transient_for(&self.window)
                .modal(true)
                .build();
            dialog.add_response("cancel", &self.tr_text("取消"));
            dialog.add_response("continue", &self.tr_text("继续重新加载"));
            dialog.set_response_appearance("continue", adw::ResponseAppearance::Destructive);
            dialog.set_close_response("cancel");
            let this = self.clone();
            let state = state.clone();
            dialog.connect_response(None, move |dialog, response| {
                dialog.close();
                if response == "continue" && this.tab_is_open(&state) {
                    this.reopen_with_encoding(&state, path.clone(), target, true);
                }
            });
            dialog.present();
            return;
        }
        let markdown = decoded.into_owned();
        {
            let mut document = state.document.borrow_mut();
            document.disk = snapshot;
            document.encoding = target;
            // 读出来的是磁盘上的内容:文档是干净的。
            document.dirty = false;
            document.pending_save = false;
            document.save_as_path = None;
        }
        self.update_tab_title(state);
        let document_id = state.document.borrow().document_id.clone();
        let payload = serde_json::json!({
            "markdown": markdown,
            "documentType": state.document.borrow().document_type,
            "readOnly": state.document.borrow().read_only.read_only,
            "initialDirty": false,
            "scrollTop": 0,
            "restoreViewState": true,
        });
        // 载入完成之后再说,否则会被那句「已加载」盖掉。
        *state.status_after_load.borrow_mut() = Some(self.tr_text("已重新加载"));
        state.webview.post_to_editor(&HostMessage::load_document(&document_id, payload));
        self.refresh_status_bar_content(state);
    }

    /// 「转换并保存为此编码」:把当前内容按目标编码写回文件。
    /// 走的是普通的保存闭环:把文档的编码换成目标编码,再保存。写盘之前(`handle_snapshot`)
    /// 会先看当前内容能不能无损写进去——写不进去的话那些字符会被换成数字字符引用,
    /// 那时不写,说明原因。
    fn convert_encoding(self: &Rc<Self>, state: &Rc<TabState>, target: EncodingDecision) {
        {
            let mut document = state.document.borrow_mut();
            if document.encoding == target {
                return;
            }
            // 文档原来带 BOM 的话,换编码之后照样带。
            document.encoding_before_conversion = Some(document.encoding);
            document.encoding = EncodingDecision { bom: document.encoding.bom, ..target };
        }
        self.refresh_status_bar_content(state);
        self.save_tab(state);
    }

    /// 换行符切换:写回 TabDocument(保存时经 apply_newline 生效)并置脏。
    fn set_active_tab_newline(self: &Rc<Self>, name: &str) {
        let Some(state) = self.active_tab() else { return };
        if state.document.borrow().read_only.read_only { return; }
        let policy = match name {
            "LF" => crate::documents::encoding::NewLinePolicy::Lf,
            "CRLF" => crate::documents::encoding::NewLinePolicy::Crlf,
            _ => return,
        };
        if state.document.borrow().newline == policy {
            return;
        }
        state.document.borrow_mut().newline = policy;
        state.document.borrow_mut().dirty = true;
        self.update_tab_title(&state);
        self.refresh_status_bar_content(&state);
    }

    /// 缩放:webview zoom level + 状态栏文本 + 设置持久化。
    /// 按百分比步进缩放当前标签(zoomIn / zoomOut 快捷键用),范围与状态栏一致。
    fn zoom_active_by(self: &Rc<Self>, delta: i32) {
        let Some(state) = self.active_tab() else { return };
        let current = (state.zoom.get() * 100.0).round() as i32;
        let next = (current + delta).clamp(50, 300);
        self.set_active_tab_zoom(next);
    }

    fn set_active_tab_zoom(self: &Rc<Self>, percent: i32) {
        let Some(state) = self.active_tab() else { return };
        self.set_tab_zoom(&state, percent, true);
    }

    /// 设置指定标签的缩放并刷新状态栏。捏合过程中逐帧调用,只在手势结束时落盘,
    /// 所以落盘与否由调用方决定。
    fn set_tab_zoom(self: &Rc<Self>, state: &Rc<TabState>, percent: i32, persist: bool) {
        self.queue_application_menu(false);
        let level = percent as f64 / 100.0;
        state.zoom.set(level);
        state.webview.set_zoom_level(level);
        self.refresh_status_bar_content(state);
        self.settings.borrow_mut().zoom_percent = percent;
        if persist {
            crate::app::persist_settings(&self.settings.borrow());
        }
    }

    /// 捏合缩放(对齐 macOS handlePinchZoom):内核报回相对手势起点的累计倍率,
    /// 宿主按「起点百分比 × 倍率」逐帧设置;手势结束时缩放比例才写入设置。
    fn handle_pinch_zoom(self: &Rc<Self>, state: &Rc<TabState>, message: &EditorMessage) {
        let Some(payload) = message.payload.as_ref() else { return };
        let Some(scale) = payload.get("scale").and_then(|v| v.as_f64()) else { return };
        let phase = payload.get("phase").and_then(|v| v.as_str()).unwrap_or("");
        let current_percent = || (state.zoom.get() * 100.0).round() as i32;
        match phase {
            "began" => state.pinch_start_zoom.set(Some(current_percent())),
            "changed" => {
                let Some(start) = state.pinch_start_zoom.get() else { return };
                let target = pinch_zoom_percent(start, scale);
                if target != current_percent() {
                    self.set_tab_zoom(state, target, false);
                }
            }
            "ended" => {
                let Some(start) = state.pinch_start_zoom.take() else { return };
                if start != current_percent() {
                    crate::app::persist_settings(&self.settings.borrow());
                }
            }
            _ => {}
        }
    }

    // 每个 WebView 独立推送大纲和状态，切回已有标签时内核不会重发。
    fn restore_outline(&self, state: &TabState) {
        self.sidebar.set_outline(&state.outline.borrow());
        if let Some(position) = state.outline_position.get() {
            self.sidebar.highlight_outline_position(position);
        }
    }

    fn refresh_tab_mode(&self) {
        let enabled = self.settings.borrow().multi_tab_enabled;
        self.tab_bar.set_visible(enabled);
        let title = self.tabs.borrow().selected_page().filter(|_| !enabled)
            .map(|page| page.title()).filter(|title| !title.is_empty());
        self.window.set_title(Some(title.as_deref().unwrap_or("MarkLeaf")));
    }

    fn refresh_selected_tab_ui(self: &Rc<Self>) {
        self.queue_application_menu(true);
        self.refresh_tab_mode();
        self.refresh_status_bar_visibility();
        if let Some(state) = self.active_tab() {
            self.save_action.set_enabled(menu_policy::is_save_enabled(&self.menu_state_for(&state)));
            self.restore_outline(&state);
            self.render_editor_status(&state);
            self.refresh_status_bar_content(&state);
            // 状态栏是整个窗口共用的:这个标签的文件已被外部删除的话,切过来时把那句话
            // 放回状态栏(它是这个标签一直存在的状态,macOS 那边是每个标签自己的状态栏)。
            if let Some(change) = state.noted_external_change.get() {
                self.set_status(&self.external_change_notice(change));
            }
        } else {
            self.save_action.set_enabled(false);
            self.refresh_source_button(false, false);
            self.sidebar.set_outline(&[]);
            self.character_count_button.borrow().set_label("");
            self.block_type_label.borrow().set_text("");
            self.position_label.borrow().set_text("");
            self.encoding_button.borrow().set_sensitive(false);
            self.newline_button.borrow().set_sensitive(false);
            self.mode_button.borrow().set_sensitive(false);
            self.zoom_button.borrow().set_sensitive(false);
        }
    }

    fn refresh_source_button(&self, source: bool, enabled: bool) {
        let button = &self.source_button;
        button.set_sensitive(enabled);
        let target = self.tr_text(if source { "可视化" } else { "源码模式" });
        if button.tooltip_text().as_deref() == Some(target.as_str()) {
            return;
        }
        if source {
            button.set_icon_name("view-reveal-symbolic");
        } else {
            button.set_child(Some(&header_symbol(false)));
            button.add_css_class("image-button");
        }
        button.set_tooltip_text(Some(&target));
        button.update_property(&[gtk::accessible::Property::Label(&target)]);
    }

    /// 刷新状态栏中依赖当前标签的文本(编码/换行/模式/缩放)。
    fn refresh_status_bar_content(self: &Rc<Self>, state: &Rc<TabState>) {
        if self.tabs.borrow().selected_page().as_ref() != Some(&state.page) {
            return;
        }
        let document = state.document.borrow();
        self.encoding_button.borrow().set_label(&document.encoding.display_name());
        self.encoding_button.borrow().set_sensitive(!document.read_only.read_only);
        self.newline_button
            .borrow()
            .set_label(document.newline.as_str());
        self.newline_button.borrow().set_sensitive(!document.read_only.read_only);
        self.mode_button.borrow().set_label(&self.tr_text(if state.source_mode.get() {
            "源码"
        } else {
            "可视化"
        }));
        self.refresh_source_button(state.source_mode.get(), document.document_type != "plainText");
        self.mode_button.borrow().set_sensitive(document.document_type != "plainText");
        let replace = crate::ui::find::replace_enabled(document.read_only.read_only, &self.find_entry.text());
        for button in [&self.find_replace_one, &self.find_replace_all] {
            button.set_sensitive(replace);
        }
        self.zoom_button
            .borrow()
            .set_label(&format!("{}%", (state.zoom.get() * 100.0).round() as i32));
        self.zoom_button.borrow().set_sensitive(true);
    }

    fn install_actions(self: &Rc<Self>, app: &adw::Application) {
        // 专用 action(导出、打印、打开文件夹、侧栏)自己挂加速键,其余命令走 win.command::<id>。
        // 键位取自默认表(叠加用户自定义);表里没有这条命令表示用户清掉了它,不挂键。
        let table_for_actions = crate::app::shortcuts(&self.settings.borrow());
        let set_dedicated_accel = |action: &str, command: &str| {
            let accel = table_for_actions.accel_for(command);
            let refs: Vec<&str> = accel.as_deref().into_iter().collect();
            app.set_accels_for_action(action, &refs);
        };
        // startup 时挂载 WebContext 数据(窗口构造时 context() 需要)。
        // 由 app.rs 保证顺序;此处防御:若缺失,首标签打开会 panic(可观测)。

        let this = self.clone();
        let open_action = gio::SimpleAction::new("open", None);
        open_action.connect_activate(move |_, _| this.run_open_dialog());
        self.window.add_action(&open_action);

        // 新建:Markdown / 纯文本(对齐桌面「新建」子菜单)。
        for (action_name, doc_type) in [("newMarkdown", "markdown"), ("newPlainText", "plainText")] {
            let this = self.clone();
            let action = gio::SimpleAction::new(action_name, None);
            action.connect_activate(move |_, _| this.create_tab_blank_with_type(doc_type));
            self.window.add_action(&action);
        }

        // 最近项目直接携带路径，打开文档时可安全更新共享的最近记录。
        let this = self.clone();
        let open_recent = gio::SimpleAction::new("openRecent", Some(glib::VariantTy::STRING));
        open_recent.connect_activate(move |_, parameter| {
            if let Some(path) = parameter.and_then(|v| v.str()).filter(|p| !p.is_empty()) {
                this.open_preferred_document(Path::new(path));
            }
        });
        self.window.add_action(&open_recent);

        // 菜单分组标题占位(GIO 菜单项必须指向 action 才渲染文本)。
        let disabled_placeholder = gio::SimpleAction::new("disabled-placeholder", None);
        disabled_placeholder.set_enabled(false);
        self.window.add_action(&disabled_placeholder);

        let this = self.clone();
        let open_recent_folder = gio::SimpleAction::new("openRecentFolder", Some(glib::VariantTy::STRING));
        open_recent_folder.connect_activate(move |_, parameter| {
            if let Some(path) = parameter.and_then(|v| v.str()).filter(|p| !p.is_empty()) {
                if Path::new(path).is_dir() {
                    this.open_workspace(Path::new(path));
                } else {
                    this.set_status(&this.tr_fmt("无法读取 %@", &[&path]));
                }
            }
        });
        self.window.add_action(&open_recent_folder);

        let this = self.clone();
        let save_action = self.save_action.clone();
        save_action.connect_activate(move |_, _| this.save_active_tab());
        self.window.add_action(&save_action);

        let this = self.clone();
        let save_as_action = gio::SimpleAction::new("saveAs", None);
        save_as_action.connect_activate(move |_, _| this.save_active_tab_as());
        self.window.add_action(&save_as_action);

        let this = self.clone();
        let source_action = gio::SimpleAction::new("sourceMode", None);
        source_action.connect_activate(move |this_window, _| {
            this.send_command_to_active("toggleSourceMode");
            let _ = this_window;
        });
        self.window.add_action(&source_action);

        // 上下文菜单命令(参数 = 命令 id)。
        let this = self.clone();
        let ctx_action = gio::SimpleAction::new("ctx-command", Some(glib::VariantTy::STRING));
        ctx_action.connect_activate(move |_, parameter| {
            if let Some(id) = parameter.and_then(|v| v.str()) {
                this.dispatch_command(id);
            }
        });
        self.window.add_action(&ctx_action);

        // 导出:打开「导出文档」窗口(PDF / HTML / 长图,对齐 macOS ⌘⇧E)。
        let this_export = self.clone();
        let export_action = gio::SimpleAction::new("export", None);
        export_action.connect_activate(move |_, _| export_dialog::show(&this_export));
        self.window.add_action(&export_action);
        set_dedicated_accel("win.export", "export");

        // 打印:打印导出 HTML(带打印友好浅色覆盖)。
        let this_print = self.clone();
        let print_action = gio::SimpleAction::new("print", None);
        print_action.connect_activate(move |_, _| export_dialog::print_active(&this_print));
        self.window.add_action(&print_action);
        set_dedicated_accel("win.print", "print");

        // 打开工作区目录 → 侧栏扫描 + inotify 监视。
        let sidebar_for_folder = self.sidebar.clone();
        let sidebar_watch_holder: Rc<RefCell<Option<Rc<Self>>>> = Rc::new(RefCell::new(None));
        let holder_for_cb = sidebar_watch_holder.clone();
        let open_folder_action = gio::SimpleAction::new("openFolder", None);
        {
            let window = self.window.clone();
            open_folder_action.connect_activate(move |_, _| {
                let dialog = gtk::FileDialog::new();
                let sidebar = sidebar_for_folder.clone();
                let holder_for_cb = holder_for_cb.clone();
                dialog.select_folder(Some(&window), None::<&gio::Cancellable>, move |result| {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            sidebar.set_workspace_root(Some(path.clone()));
                            if let Some(this) = holder_for_cb.borrow().as_ref() {
                                this.start_workspace_watcher(&path);
                                {
                                    let name = path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                                    let mut settings = this.settings.borrow_mut();
                                    settings.remember_recent_folder(
                                        path.to_string_lossy().as_ref(),
                                        &name,
                                    );
                                }
                                crate::app::persist_settings(&this.settings.borrow());
                            }
                        }
                    }
                });
            });
        }
        *sidebar_watch_holder.borrow_mut() = Some(self.clone());
        let _ = &sidebar_watch_holder;
        self.window.add_action(&open_folder_action);
        set_dedicated_accel("win.openFolder", "openFolder");
        set_dedicated_accel("win.toggleSidebar", "toggleSidebar");

        let this = self.clone();
        let new_workspace_file = gio::SimpleAction::new("newWorkspaceMarkdown", None);
        new_workspace_file.connect_activate(move |_, _| this.create_markdown_from_sidebar());
        self.window.add_action(&new_workspace_file);

        // 侧栏开关动作(动画开合)。
        let this_for_toggle = self.clone();
        let toggle_sidebar_action = gio::SimpleAction::new("toggleSidebar", None);
        toggle_sidebar_action.connect_activate(move |_, _| {
            this_for_toggle.animate_sidebar_toggle();
        });
        self.window.add_action(&toggle_sidebar_action);

        // 关闭窗口动作(快捷键 Ctrl+Shift+W,文件菜单的「关闭窗口」也指向它):关的是这一扇
        // 窗口自己。原先关的是窗口表里最后建的那扇——开着两个窗口时,在先开的那个里按
        // Ctrl+Shift+W 会关错窗口。
        let close_action = gio::SimpleAction::new("close-window", None);
        {
            let this = self.clone();
            close_action.connect_activate(move |_, _| {
                this.window.close();
            });
        }
        self.window.add_action(&close_action);


        // 加速键:默认表里的每个命令都挂到 win.command::<id> 上。这条路由经 command_router
        // 分派,内核直通命令和宿主命令都能到达,所以编辑类、插入类、文件类快捷键都靠它生效。
        // 少数命令另有专用 action(win.export 等),它们自己会挂加速键,这里跳过以免覆盖。
        let table = crate::app::shortcuts(&self.settings.borrow());
        for (command, accel) in table.bindings() {
            if DEDICATED_ACTIONS.contains(&command) {
                continue;
            }
            app.set_accels_for_action(&format!("win.command::{command}"), &[accel]);
        }
        // 关闭窗口:键取自快捷键表(用户改过或清掉都按表来)。
        set_dedicated_accel("win.close-window", "closeWindow");
    }

    fn apply_shortcuts(self: &Rc<Self>, _app: &adw::Application) {
        // 补充的按键(编辑类)在 M4 打磨;核心集已在 install_actions 注册。
    }

    /// 快捷键窗口改完键位之后重新挂一遍加速键:所有默认命令逐个设成当前值,
    /// 清掉的命令设成空表(只改表不重设的话,旧键还会继续生效)。
    pub fn reapply_shortcuts(self: &Rc<Self>) {
        let Some(app) = self.window.application().and_then(|app| app.downcast::<adw::Application>().ok()) else { return };
        let current = crate::app::shortcuts(&self.settings.borrow());
        let defaults = crate::ui::shortcuts::default_table();
        for (command, _) in defaults.bindings() {
            let accels = current.accel_for(command).map(|accel| vec![accel]).unwrap_or_default();
            let actions = match command {
                "quit" => continue,
                "export" => vec!["win.export".to_string()],
                "print" => vec!["win.print".to_string()],
                "openFolder" => vec!["win.openFolder".to_string()],
                "toggleSidebar" => vec!["win.toggleSidebar".to_string()],
                "closeWindow" => vec!["win.close-window".to_string()],
                _ => vec![format!("win.command::{command}")],
            };
            for action in actions {
                let refs: Vec<&str> = accels.iter().map(String::as_str).collect();
                app.set_accels_for_action(&action, &refs);
            }
        }
        let quit = current.accel_for("quit");
        let quit_refs: Vec<&str> = quit.as_deref().into_iter().collect();
        app.set_accels_for_action("app.quit", &quit_refs);
    }

    fn active_tab(self: &Rc<Self>) -> Option<Rc<TabState>> {
        let view = self.tabs.borrow();
        let selected = view.selected_page()?;
        self.tab_states
            .borrow()
            .iter()
            .find(|state| state.page == selected)
            .cloned()
    }

    /// 打开文件夹作为工作区:文件夹对话框 → 侧栏扫描 + inotify 监视 + 记录最近文件夹。
    /// win.openFolder 专用 action 和 win.command::openFolder 共用这一处。
    fn run_open_folder_dialog(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::new();
        let this = self.clone();
        dialog.select_folder(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            let Ok(file) = result else { return };
            let Some(path) = file.path() else { return };
            this.sidebar.set_workspace_root(Some(path.clone()));
            this.start_workspace_watcher(&path);
            {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                let mut settings = this.settings.borrow_mut();
                settings.remember_recent_folder(path.to_string_lossy().as_ref(), &name);
            }
            crate::app::persist_settings(&this.settings.borrow());
        });
    }

    fn save_active_tab(self: &Rc<Self>) {
        if let Some(state) = self.active_tab() {
            self.save_tab(&state);
        }
    }

    /// 保存全部:遍历标签逐个保存(无路径的未命名文档弹另存为)。
    /// 工作区右键命令分派:文件系统变更走 mutation + 重扫;剪贴板/打开直达。
    fn handle_workspace_context_command(
        self: &Rc<Self>,
        target: &crate::ui::sidebar::ContextTarget,
        action: &str,
        relative: &str,
    ) {
        let Some(root) = self.workspace_root.borrow().clone() else {
            return;
        };
        let refresh = || {
            self.sidebar.set_workspace_root(Some(root.clone()));
        };
        match action {
            "open" => {
                self.open_workspace_document(&root.join(relative), None);
            }
            "newMarkdown" | "newPlainText" => {
                self.prompt_new_workspace_file(&root, relative, action == "newMarkdown");
            }
            "newFolder" => {
                self.prompt_new_workspace_folder(&root, relative);
            }
            "rename" => {
                self.prompt_rename_entry(&root, relative);
            }
            "delete" => {
                self.confirm_delete_entry(&root, target);
            }
            "copyPath" => {
                self.copy_text_to_clipboard(&root.join(relative).to_string_lossy());
                self.set_status(&self.tr_text("路径已复制"));
            }
            "copyContent" => {
                let path = root.join(relative);
                for window in self.windows.borrow().iter() {
                    if let Some(state) = window.tab_states.borrow().iter().find(|state| {
                        state.document.borrow().path.as_ref() == Some(&path)
                    }) {
                        window.copy_tab_contents(state);
                        return;
                    }
                }
                match crate::workspace::mutation::read_text(&root, relative) {
                    Ok(text) => {
                        self.copy_text_to_clipboard(&text);
                        self.set_status(&self.tr_text("已复制"));
                    }
                    Err(err) => self.set_status(&self.tr_fmt("读取失败：%@", &[&err])),
                }
            }
            "refresh" => {
                refresh();
            }
            "closeWorkspace" => self.close_workspace(),
            _ => {}
        }
    }

    /// 侧栏宽度上下限。下限取侧栏内容的最小宽度(由 Paned 守住);上限对齐 macOS
    /// `SidebarLayout.maximumSidebarWidth`:总宽减去编辑器的最小宽度。
    fn sidebar_width_range(&self) -> (i32, i32) {
        sidebar_width_range(self.sidebar.min_width(), self.paned.width())
    }

    fn clamp_sidebar_width(&self, width: i32) -> i32 {
        let (min_width, max_width) = self.sidebar_width_range();
        width.clamp(min_width, max_width)
    }

    fn animate_sidebar_toggle(self: &Rc<Self>) {
        let current = self.paned.position();
        let previous = self.sidebar_animation.borrow_mut().take();
        let opening = if let Some(animation) = previous {
            animation.source.remove();
            !animation.opening
        } else {
            if current > 0 {
                self.sidebar_width_memory.set(self.clamp_sidebar_width(current));
            }
            current == 0
        };
        let target = if opening {
            self.clamp_sidebar_width(self.sidebar_width_memory.get())
        } else {
            0
        };
        if current == target {
            return;
        }
        // 收起后和动画过程中允许收缩到 0;展开完成后恢复由 Paned 守住最小宽度。
        self.paned.set_shrink_start_child(true);
        let finish = move |window: &Rc<Self>| {
            window.sidebar_animation.borrow_mut().take();
            if window.paned.position() > 0 {
                window.paned.set_shrink_start_child(false);
            }
        };
        if !self.paned.settings().is_gtk_enable_animations() {
            self.paned.set_position(target);
            finish(self);
            return;
        }

        // 虚拟机中的帧时钟可能停顿，用主循环定时更新，并按实际耗时插值。
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let duration = Duration::from_millis(180);
        let window = Rc::downgrade(self);
        let source = glib::timeout_add_local(Duration::from_millis(15), move || {
            let Some(window) = window.upgrade() else { return glib::ControlFlow::Break };
            let progress = (start.elapsed().as_secs_f64() / duration.as_secs_f64()).min(1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            let position = current as f64 + (target - current) as f64 * eased;
            window.paned.set_position(position.round() as i32);
            if progress >= 1.0 {
                finish(&window);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        self.sidebar_animation.replace(Some(SidebarAnimation { source, opening }));
    }

    /// 「只读模式」命令(对齐 macOS toggleReadOnlyMode):权限只读的文档解不开,状态栏说明;
    /// 有未保存的修改先走「保存 / 不保存 / 取消」;其余直接切换。
    fn toggle_read_only_mode(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let (current, dirty) = {
            let document = state.document.borrow();
            (document.read_only, document.dirty)
        };
        match current.toggle(dirty) {
            Toggle::BlockedFileNotWritable => self.set_status(&self.tr_text("文件系统权限为只读")),
            Toggle::ResolveUnsavedChanges => self.request_read_only_disposition(&state),
            Toggle::MakeReadOnly => self.apply_read_only(&state, true),
            Toggle::MakeEditable => self.apply_read_only(&state, false),
        }
    }

    /// 转只读之前处置未保存的修改:保存(有路径直接存,没有先另存为)/ 不保存 / 取消。
    /// 保存是异步的,成功之后由 handle_snapshot 续做切换。
    fn request_read_only_disposition(self: &Rc<Self>, state: &Rc<TabState>) {
        let name = self.tab_display_name(&state.document.borrow());
        let (dirty, has_file) = {
            let document = state.document.borrow();
            (document.dirty, document.path.is_some())
        };
        // 未命名文档问「保存…」:转只读之前先选位置存下来(macOS 相同)。
        let state_for_save = state.clone();
        let writable = !state.document.borrow().read_only.read_only;
        let decision = super::disposition::decision_for_close(dirty, has_file, writable, self.settings.borrow().auto_save_enabled);
        if decision == super::disposition::Decision::AutoSave {
            state_for_save.read_only_after_save.set(true);
            self.save_tab(&state_for_save);
            return;
        }
        self.ask_disposition(decision, &name, move |this, response| {
            match response {
                "save" => {
                    state_for_save.read_only_after_save.set(true);
                    this.save_tab(&state_for_save);
                }
                "discard" => {
                    // 放弃修改:内容原样留在编辑器里,只是不再当作未保存。
                    state_for_save.document.borrow_mut().dirty = false;
                    this.update_tab_title(&state_for_save);
                    this.apply_read_only(&state_for_save, true);
                }
                _ => {}
            }
        });
    }

    /// 把只读状态下发给内核并记在文档上;标签标题带上只读标记,状态栏报一声。
    fn apply_read_only(self: &Rc<Self>, state: &Rc<TabState>, read_only: bool) {
        state.document.borrow_mut().read_only.read_only = read_only;
        self.send_command(state, "setReadOnly", if read_only { "1" } else { "0" });
        self.update_tab_title(state);
        self.refresh_status_bar_content(state);
        self.set_status(&self.tr_text(if read_only { "已开启只读模式" } else { "已关闭只读模式" }));
    }

    /// 另存为(或工作区重命名)之后文档按新文件重新推导只读状态:原先要求的只读取消,
    /// 新文件不可写则锁定。返回状态有没有变。
    fn refresh_read_only_after_move(self: &Rc<Self>, state: &Rc<TabState>) {
        let path = state.document.borrow().path.clone();
        let Some(path) = path else { return };
        let next = state_after_save_as(&path);
        let changed = {
            let mut document = state.document.borrow_mut();
            let changed = document.read_only != next;
            document.read_only = next;
            changed
        };
        if changed {
            self.send_command(state, "setReadOnly", if next.read_only { "1" } else { "0" });
            self.update_tab_title(state);
            self.refresh_status_bar_content(state);
        }
    }

    /// 文本写入系统剪贴板。
    fn copy_text_to_clipboard(self: &Rc<Self>, text: &str) {
        self.window
            .clipboard()
            .set_text(text);
    }

    /// 当前标签的命令状态(右键菜单与宿主命令的前提都从这里读)。
    fn command_state(self: &Rc<Self>) -> Option<crate::bridge::command_state::CommandState> {
        self.active_tab().map(|state| state.command_state.borrow().clone())
    }

    /// 对话框的选区看护(见 ui::dialogs::SelectionGuard):布防/收防都发给弹出那一刻的活动标签,
    /// 对话框开着期间用户切了标签也不会发错。
    ///
    /// 交还焦点分两步:先把 GTK 焦点给 WebView,再让页面把焦点落到编辑器上(见 native-shim.js 的
    /// refocusEditor)。只做第一步时 WebView 有焦点、页面里却没有元素被聚焦——内核以为编辑器
    /// 还是失焦的,接着打字没有反应,看护恢复的选区也显示不出来。
    fn selection_guard(self: &Rc<Self>) -> SelectionGuard {
        let webview = Rc::new(self.active_tab().map(|state| state.webview.clone()));
        let for_scripts = webview.clone();
        SelectionGuard::new(
            move |script| {
                if let Some(webview) = for_scripts.as_ref() {
                    webview.run_script(script);
                }
            },
            move || {
                if let Some(webview) = webview.as_ref() {
                    webview.widget().grab_focus();
                    webview.run_script("window.__markleafLinux && window.__markleafLinux.refocusEditor()");
                }
            },
        )
    }

    /// 主菜单每次弹出前做的事:按此刻的现状重建模型、刷新每个动作的可点与勾选,
    /// 再给新浮层挂上选区看护。
    ///
    /// 模型要重建是因为最近项目、标签数、有没有修改这些现状一直在变;GTK 把条目的可点与
    /// 勾选都落在动作上,所以重建之后要逐个刷新动作(refresh_menu_actions)。
    ///
    /// 菜单浮层同样会抢编辑器的键盘焦点,不布防的话「选中文字 › 格式 › 加粗」落不到选区上。
    /// 布防/收防每次都发给当时的活动标签;浮层是每次弹出新建的,看护也每次重新挂。
    fn guard_main_menu(self: &Rc<Self>, menu_button: gtk::MenuButton) {
        let this = self.clone();
        menu_button.set_create_popup_func(move |button| {
            this.rebuild_main_menu(button);
        });
    }

    /// 按此刻的现状新建主菜单的模型。汉堡按钮(每次弹出前)与菜单栏(每个顶层菜单弹出前)
    /// 共用这一份:条目(最近项目、快捷键提示)、条目所指的动作、动作的可点与勾选都是新的。
    fn fresh_main_menu(self: &Rc<Self>) -> gio::Menu {
        // 模型里用到的每个命令都要先有动作:条目指向的动作不存在时,GTK 不显示该条目。
        let (recent_files, recent_folders) = {
            let settings = self.settings.borrow();
            let pair = |entries: &[crate::data::settings::RecentEntry]| {
                entries.iter().map(|entry| (entry.name.clone(), entry.path.clone())).collect::<Vec<_>>()
            };
            let (files, folders) = settings.recent_menu_entries();
            (settings.record_recent_files.then(|| pair(files)),
             settings.record_recent_folders.then(|| pair(folders)))
        };
        // 条目旁的快捷键提示取自此刻的快捷键表(默认表经用户自定义覆盖之后的):菜单每次弹出
        // 都重建,改过快捷键之后再开菜单,提示就是新的。
        let shortcuts = crate::app::shortcuts(&self.settings.borrow());
        let model = menus::main_menu_model(&self.lang(), recent_files.as_deref(), recent_folders.as_deref(), &|command| {
            shortcuts.accel_for(command)
        });
        for command in menus::model_commands(model.upcast_ref::<gio::MenuModel>()) {
            self.menu_action(&command);
        }
        self.refresh_menu_actions();
        model
    }

    // GTK ignores action state on submenu parents. Set the native model button
    // indicator after building the popover, keeping its label and submenu intact.
    fn mark_style_groups(self: &Rc<Self>, popover: &gtk::PopoverMenu) {
        let active = self.active_tab();
        let kernel = active.as_ref().map(|tab| tab.command_state.borrow());
        let mut pending = vec![popover.clone().upcast::<gtk::Widget>()];
        let groups = [
            (self.tr_text("段落样式"), "paragraphStyleParent"),
            (self.tr_text("标题"), "headingParent"),
            (self.tr_text("列表"), "listParent"),
        ];
        while let Some(widget) = pending.pop() {
            let mut child = widget.first_child();
            while let Some(item) = child {
                child = item.next_sibling();
                pending.push(item);
            }
            if widget.type_().name() != "GtkModelButton" { continue; }
            let Some(text) = widget.property::<Option<String>>("text") else { continue };
            let Some((_, command)) = groups.iter().find(|(title, _)| title == &text) else { continue };
            if !menu_model::parent_checked(command, kernel.as_deref()) { continue; }
            let Some(role) = widget.find_property("role") else { continue };
            let Some(roles) = glib::EnumClass::with_type(role.value_type()) else { continue };
            if let Some(check) = roles.value_by_nick("check") {
                widget.set_property_from_value("role", &check.to_value(&roles));
                widget.set_property("active", true);
                // A check role replaces GTK's trailing arrow. Keep the submenu affordance.
                let arrow = gtk::Image::from_icon_name("go-next-symbolic");
                arrow.set_can_target(false);
                arrow.set_opacity(0.35);
                arrow.set_parent(&widget);
                widget.connect_destroy(move |_| {
                    if arrow.parent().is_some() {
                        arrow.unparent();
                    }
                });
            }
        }
    }

    /// 弹出前的那次重建:见 [`guard_main_menu`](Self::guard_main_menu)。
    fn rebuild_main_menu(self: &Rc<Self>, menu_button: &gtk::MenuButton) {
        let model = self.fresh_main_menu();
        // 弹出层用 PopoverMenu(它是 gtk::Popover,能挂 show/closed 的看护);条目仍然是
        // GtkModelButton。PopoverMenuBar 是菜单栏形态的独立控件,不挂在按钮上。
        //
        // 形态取 NESTED(子菜单逐层弹出),不用默认的 SLIDING(翻页)。翻页形态把子菜单的页
        // 存进一个 GtkStack,页名就是条目的标题:4.14 与 4.22 的 gtkmenusectionbox.c 都是按标题
        // 存页、也按标题取页。「插入 › 图片」和「格式 › 图片」同名,于是撞在同一页上,点「插入 ›
        // 图片」打开的是「格式 › 图片」那一页,两项插入图片就点不到了(每次打开还报 duplicate
        // child name in GtkStack)。逐层弹出时每个子菜单是自己的浮层,互不相干。嵌套形态要
        // GTK 4.14 起(v4_14 feature),正是基线 Ubuntu 24.04。
        //
        // 选区看护只挂在这个主浮层上:子浮层弹出、收回时主浮层不收,选区由主浮层的看护守着;
        // 子浮层里的条目按下之后整个菜单收起,焦点照常交还编辑器。
        let popover = gtk::PopoverMenu::from_model_full(&model, gtk::PopoverMenuFlags::NESTED);
        menu_button.set_popover(Some(&popover));
        self.mark_style_groups(&popover);

        // 看护与对话框、标签右键菜单是同一个(selection_guard):对着弹出那一刻的活动标签,
        // 关闭时把焦点真正交还给编辑器(只把 GTK 焦点给 WebView 是不够的,见 native-shim.js)。
        guard_popover(popover.upcast_ref::<gtk::Popover>(), &self.selection_guard());
        let weak = Rc::downgrade(self);
        popover.connect_closed(move |_| {
            if let Some(owner) = weak.upgrade() {
                owner.queue_application_menu(false);
            }
        });
    }

    /// 主菜单的形态(视图菜单里「展开菜单栏」的勾选,设置键 menuBarVisible):菜单栏和汉堡按钮共用标题栏右端。
    fn apply_menu_bar_form(self: &Rc<Self>) {
        self.queue_application_menu(true);
        let external = self.window.settings().is_gtk_shell_shows_menubar()
            && self.window.application().and_then(|app| app.menubar()).is_some();
        let shown = !external && self.settings.borrow().menu_bar_visible;
        self.hamburger.set_visible(!external && !shown);
        if shown {
            // 顶层菜单只在第一次用到时建:默认的汉堡形态下不花这份启动时间。
            if !self.menu_bar_loaded.get() {
                self.install_menu_bar();
                self.menu_bar_loaded.set(true);
            }
            if self.menu_bar.parent().is_none() {
                self.header.pack_end(&self.menu_bar);
            }
        } else if self.menu_bar.parent().is_some() {
            self.header.remove(&self.menu_bar);
        }
    }

    /// 建菜单栏:顶层的几个菜单(文件、编辑……)建一次。它们底下各自的浮层是 GTK 在设模型时
    /// 就建好的,这里只挂两样东西——弹出时把那一层换成新建的模型,关闭时收防。
    ///
    /// PopoverMenuBar 没有「弹出之前」的回调;整条换一次模型要几十毫秒,浮层对象也会全部
    /// 重建。所以现状不在这里重建,只在每个顶层菜单弹出时换它自己那一层(十几毫秒,
    /// 发生在第一帧画出来之前)。
    fn install_menu_bar(self: &Rc<Self>) {
        let model = self.fresh_main_menu();
        self.menu_bar.set_menu_model(Some(&model));
        for popover in menu_bar_submenus(&self.menu_bar) {
            let weak = Rc::downgrade(self);
            popover.connect_show(move |popover| {
                if let Some(window) = weak.upgrade() {
                    window.menu_bar_submenu_opens(popover);
                }
            });
            let weak = Rc::downgrade(self);
            popover.connect_closed(move |popover| {
                if let Some(window) = weak.upgrade() {
                    window.menu_bar_submenu_closes(popover);
                }
            });
        }
        // 指针一进菜单栏,GTK 就把键盘焦点交给指针底下的顶层菜单(方向键由此可用),编辑器
        // 随之失焦——鼠标只是扫过标题栏也会这样。进来时先布防选区看护,出去时收防并把焦点
        // 还给编辑器。放在捕获阶段:要赶在顶层菜单抢焦点之前布防。
        let motion = gtk::EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        motion.connect_enter(move |_, _, _| {
            if let Some(window) = weak.upgrade() {
                window.menu_bar_hovered();
            }
        });
        let weak = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            if let Some(window) = weak.upgrade() {
                window.menu_bar_left();
            }
        });
        self.menu_bar.add_controller(motion);
    }

    /// 菜单栏的一个顶层菜单要弹出了:先布防选区看护(浮层是长命的,上一次的看护对着当时的
    /// 活动标签),再把这个浮层的模型换成按此刻的现状新建的、它自己那一层的。换模型发生在
    /// 第一帧画出来之前,用户看不到旧内容。
    fn menu_bar_submenu_opens(self: &Rc<Self>, popover: &gtk::PopoverMenu) {
        let guard = self.selection_guard();
        (guard.arm)();
        *self.menu_bar_guard.borrow_mut() = Some((popover.downgrade(), guard));
        let Some(index) = menu_bar_position(popover) else { return };
        let model = self.fresh_main_menu();
        let section = model.item_link(index as i32, "submenu");
        popover.set_menu_model(section.as_ref());
        self.mark_style_groups(popover);
    }

    /// 菜单栏的一个顶层菜单收起了:收防,之后把焦点交还编辑器。关着的若不是看护所属的那个浮层
    /// (用户从一个顶层菜单直接移到了另一个,新的看护已经接手),不动新的。
    fn menu_bar_submenu_closes(self: &Rc<Self>, popover: &gtk::PopoverMenu) {
        self.queue_application_menu(false);
        let armed = self.menu_bar_guard.borrow_mut().take();
        let Some((owner, guard)) = armed else { return };
        if owner.upgrade().is_some_and(|owner| owner == *popover) {
            (guard.release)();
            // 指针进来时布的那个防已被这一个接手(页面上只留后来者),不必再收。
            self.menu_bar_hover_guard.borrow_mut().take();
            self.settle_menu_bar(guard.refocus.clone());
        }
    }

    /// 指针进了菜单栏:布防选区看护(见 [`install_menu_bar`](Self::install_menu_bar))。
    fn menu_bar_hovered(self: &Rc<Self>) {
        if self.menu_bar_hover_guard.borrow().is_some() {
            return;
        }
        let guard = self.selection_guard();
        (guard.arm)();
        *self.menu_bar_hover_guard.borrow_mut() = Some(guard);
    }

    /// 指针离开了菜单栏:收防;没有顶层菜单开着就把焦点还给编辑器。
    fn menu_bar_left(self: &Rc<Self>) {
        self.queue_application_menu(false);
        let Some(guard) = self.menu_bar_hover_guard.borrow_mut().take() else { return };
        (guard.release)();
        self.settle_menu_bar(guard.refocus.clone());
    }

    /// 菜单栏的浮层收起、指针离开之后:等界面安定下来再看一眼(关闭动画、GTK 还焦点都在这前后),
    /// 没有顶层菜单开着、键盘焦点没有落在别处时把它交还给编辑器。从一个顶层菜单直接移到另一个
    /// (旧的收起、新的弹出)时新的正开着,焦点留给它。
    fn settle_menu_bar(self: &Rc<Self>, refocus: Rc<dyn Fn()>) {
        let this = self.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
            let open = menu_bar_submenus(&this.menu_bar).iter().any(|popover| popover.is_visible());
            if !open && this.focus_should_return_to_editor() {
                refocus();
            }
        });
    }

    /// 键盘焦点该不该交还给编辑器:停在标题栏上(菜单栏的顶层菜单、汉堡按钮)、停在 WebView 上
    /// (页面里却没有元素被聚焦)、或者哪儿都没有时该还;在侧栏、别的对话框上时不动。
    fn focus_should_return_to_editor(self: &Rc<Self>) -> bool {
        match RootExt::focus(&self.window) {
            None => true,
            Some(focused) => {
                focused.ancestor(gtk::HeaderBar::static_type()).is_some()
                    || self.active_tab().is_some_and(|state| state.webview.widget() == &focused)
            }
        }
    }

    /// 发一条带 text 的内核命令到指定标签。
    fn send_command(&self, state: &Rc<TabState>, command: &str, text: &str) {
        let document_id = state.document.borrow().document_id.clone();
        state.webview.post_to_editor(&HostMessage::command_with_request(
            &document_id,
            0,
            serde_json::json!({ "command": command, "text": text }),
            None,
        ));
    }

    /// 发一条命令并等内核回包:commandResult 到达时把 success 交给 `on_result`;
    /// 内核迟迟不回包(10 秒)按失败处理。权威校验在内核,宿主负责把结果告诉用户。
    fn send_command_with_result(
        self: &Rc<Self>,
        state: &Rc<TabState>,
        command: &str,
        text: &str,
        on_result: impl FnOnce(bool) + 'static,
    ) {
        let request_id = format!("command-{}", self.command_request_seq.get() + 1);
        self.command_request_seq.set(self.command_request_seq.get() + 1);
        self.command_requests.borrow_mut().insert(request_id.clone(), Box::new(on_result));
        let document_id = state.document.borrow().document_id.clone();
        state.webview.post_to_editor(&HostMessage::command_with_request(
            &document_id,
            0,
            serde_json::json!({ "command": command, "text": text }),
            Some(&request_id),
        ));
        let this = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(10), move || {
            if let Some(done) = this.command_requests.borrow_mut().remove(&request_id) {
                done(false);
            }
        });
    }

    /// 插入/编辑超链接:输入地址,地址合法时才可确认,确认后交给内核 setLink。
    fn prompt_link(self: &Rc<Self>, initial: Option<String>) {
        let Some(state) = self.active_tab() else { return };
        let heading = self.tr_text("插入超链接");
        let body = self.tr_text("输入链接地址：");
        let initial = initial.unwrap_or_default();
        let lang = self.lang();
        let prompt =
            Prompt::new(&heading, &initial, &lang).body(&body).accept(crate::bridge::command_payload::is_allowed_link_address);
        let this = self.clone();
        prompt_text(&self.window, prompt, &self.selection_guard(), move |address| this.send_command(&state, "setLink", &address));
    }

    /// 编辑表格/图片标题:留空即清除,确认后发对应的内核命令。
    /// `heading` 是已经翻好的对话框标题(「编辑表格标题」/「编辑图片标题」)。
    fn prompt_caption(self: &Rc<Self>, command: &'static str, heading: String) {
        let Some(state) = self.active_tab() else { return };
        let body = self.tr_text("输入标题：");
        let label = self.tr_text("标题");
        let caption = state.command_state.borrow().caption().unwrap_or_default().to_string();
        let lang = self.lang();
        let prompt = Prompt::new(&heading, &caption, &lang).body(&body).label(&label).accept(|_| true);
        let this = self.clone();
        let status = self.tr_text("标题已更新");
        let guard = self.selection_guard();
        prompt_text(&self.window, prompt, &guard, move |text| {
            this.send_command(&state, command, &text);
            this.set_status(&status);
        });
    }

    /// 块级公式的编号:留空即清除;只有 `1` 或 `1.1` 这样的分级数字可用。
    fn prompt_math_number(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let context = state.command_state.borrow().clone();
        // 前提与 macOS setMathNumber 一致:光标在块级公式里,非源码模式,非只读。
        if !context.math_block() || context.source_mode() || context.read_only() {
            return;
        }
        let heading = self.tr_text("公式编号");
        let initial = context.math_number().unwrap_or_default().to_string();
        let lang = self.lang();
        let prompt = Prompt::new(&heading, &initial, &lang).accept(crate::bridge::command_payload::is_valid_math_number);
        let this = self.clone();
        let status = self.tr_text("公式编号已更新");
        let guard = self.selection_guard();
        prompt_text(&self.window, prompt, &guard, move |number| {
            this.send_command(&state, "setMathNumber", &number);
            this.set_status(&status);
        });
    }

    /// 重设脚注编号:内核确认后,定义与所有引用一并改成新的标识。
    fn prompt_reset_footnote_label(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let context = state.command_state.borrow().clone();
        let Some(old_label) = context.footnote_definition_label().map(str::to_string) else { return };
        let heading = self.tr_text("重设脚注编号");
        let body = self.tr_text("新的脚注编号：");
        let initial = old_label.clone();
        let lang = self.lang();
        let prompt = Prompt::new(&heading, &initial, &lang).body(&body);
        let this = self.clone();
        let status = self.tr_text("已重设脚注编号");
        let failure = self.tr_text("脚注编号不能为空，且不能包含 ] 或换行符");
        let guard = self.selection_guard();
        prompt_text(&self.window, prompt, &guard, move |new_label| {
            // 与原编号相同:没有要做的事。
            if new_label == old_label {
                return;
            }
            let on_result = this.clone();
            this.send_command_with_result(
                &state,
                "resetFootnoteLabel",
                &reset_footnote_label_text(&old_label, &new_label),
                move |success| {
                    if success {
                        on_result.set_status(&status);
                    } else {
                        alert(&on_result.window, &failure, &on_result.language());
                    }
                },
            );
        });
    }

    /// 插入脚注:填标识与正文,内核确认后插入引用和定义。
    fn prompt_insert_footnote(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let this = self.clone();
        let status = self.tr_text("已插入脚注");
        let failure = self.tr_text("脚注编号已存在或无效，请使用其他编号。");
        let lang = self.lang();
        let guard = self.selection_guard();
        prompt_footnote(&self.window, &lang, &guard, move |footnote| {
            let on_result = this.clone();
            this.send_command_with_result(
                &state,
                "insertFootnote",
                &insert_footnote_text(&footnote.label, &footnote.note),
                move |success| {
                    if success {
                        on_result.set_status(&status);
                    } else {
                        alert(&on_result.window, &failure, &on_result.language());
                    }
                },
            );
        });
    }

    /// 插入表格:在网格或数字框里选定行列数后交给内核。
    fn prompt_table_size(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let this = self.clone();
        let lang = self.lang();
        let guard = self.selection_guard();
        prompt_table_size(&self.window, &lang, &guard, move |rows, columns| {
            this.send_command(&state, "insertTable", &table_command_text(rows, columns));
        });
    }

    /// 声明代码语言:选常用语言或自定义;「未指定」清除声明。
    fn prompt_code_language(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let current = state.command_state.borrow().code_block_language().unwrap_or_default().to_string();
        let this = self.clone();
        let lang = self.lang();
        let status = self.tr_text("代码语言已更新");
        let guard = self.selection_guard();
        pick_code_language(&self.window, &lang, &current, &guard, move |language| {
            this.send_command(&state, "setCodeBlockLanguage", &language);
            this.set_status(&status);
        });
    }

    /// 输入对话框(单行,确认回调拿到去掉首尾空白的文本);取消或关闭不做任何事。
    fn prompt_text_input(
        self: &Rc<Self>,
        title: &str,
        initial: &str,
        on_confirm: impl Fn(String) + 'static,
    ) {
        let lang = self.lang();
        let guard = self.selection_guard();
        crate::ui::dialogs::prompt_name(&self.window, title, initial, &lang, &guard, on_confirm);
    }

    /// 代码块的语言按钮报来某个位置的代码块与它当前的语言:弹出选择器,选定后给那个
    /// 位置的代码块声明(用户此刻的光标可能不在那个代码块里,所以按位置改,不走当前选区)。
    fn pick_code_language_at(self: &Rc<Self>, state: &Rc<TabState>, position: i64, current: &str) {
        let current = current.to_string();
        let this = self.clone();
        let state = state.clone();
        let lang = self.lang();
        let status = self.tr_text("代码语言已更新");
        let guard = self.selection_guard();
        pick_code_language(&self.window, &lang, &current, &guard, move |language| {
            this.send_command(&state, "setCodeBlockLanguageAt", &code_language_at_text(position, &language));
            this.set_status(&status);
        });
    }

    /// 复制整段代码(代码块与 Front Matter 的复制按钮):写进剪贴板,状态栏报结果。
    fn copy_code_block_text(self: &Rc<Self>, text: &str) {
        self.window.clipboard().set_text(text);
        self.set_status(&self.tr_text("已复制"));
    }

    /// 查找栏的「当前 / 总数」:`1 / 3`。没有匹配时空着;内核报来的总数是 0。
    fn show_find_count(&self, payload: Option<&serde_json::Value>) {
        if !self.find_bar.is_search_mode() || self.find_entry.text().is_empty() { return; }
        // 全部替换的回包是 { current, total, replaced }:报「已替换 N 处」。
        if let Some(replaced) = payload.and_then(|payload| payload.get("replaced")).and_then(serde_json::Value::as_u64) {
            self.find_count.set_text(&self.tr_fmt("已替换 %d 处", &[&replaced]));
            return;
        }
        match crate::ui::find::find_result(payload) {
            Some((current, total)) => self.find_count.set_text(&format!("{current} / {total}")),
            None => self.find_count.set_text(""),
        }
    }

    /// 转到脚注引用:光标在脚注定义上时,跳到文档里第一处引用它的地方。内核找不到时报失败。
    fn go_to_footnote_reference(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let Some(label) = state.command_state.borrow().footnote_definition_label().map(str::to_string) else { return };
        let this = self.clone();
        let missing = self.tr_text("找不到引用！");
        self.send_command_with_result(&state, "goToFootnoteReference", &label, move |success| {
            if !success {
                alert(&this.window, &missing, &this.language());
            }
        });
    }

    /// 重命名后同步已打开标签:路径、磁盘基线、标题、恢复快照 path 字段。
    fn sync_tabs_after_rename(self: &Rc<Self>, old_abs: &Path, new_abs: &Path) {
        self.sync_workspace_change(old_abs, Some(new_abs));
    }

    /// 路径按组件匹配，改名或移除目录时同时处理所有窗口里的子文档。
    pub fn sync_workspace_change(self: &Rc<Self>, old: &Path, new: Option<&Path>) {
        let (_, state_dir) = crate::app::storage_dirs();
        let recovery_dir = state_dir.join("recovery");
        let mut windows = self.windows.borrow().clone();
        if !windows.iter().any(|w| Rc::ptr_eq(w, self)) {
            windows.push(self.clone());
        }
        {
            let mut settings = self.settings.borrow_mut();
            if settings.sync_recent_paths(old, new) {
                crate::app::persist_settings(&settings);
            }
        }
        for window in windows {
            // 另一个窗口可能直接以被移动的目录或其子目录为根。
            if let Some(root) = window.workspace_path() {
                if let Ok(suffix) = root.strip_prefix(old) {
                    if let Some(base) = new {
                        let target = if suffix.as_os_str().is_empty() { base.to_owned() } else { base.join(suffix) };
                        let page = window.sidebar.current_page();
                        window.sidebar.set_workspace_root(Some(target.clone()));
                        window.sidebar.show_page(page);
                        window.start_workspace_watcher(&target);
                    } else {
                        window.close_workspace();
                    }
                }
            }
            crate::data::session::sync_closed_paths(&mut window.closed_tabs.borrow_mut(), old, new);
            window.refresh_menu_actions();
            let mut changed = false;
            for state in window.tab_states.borrow().clone() {
                let Some(path) = state.document.borrow().path.clone() else { continue };
                let Ok(suffix) = path.strip_prefix(old) else { continue };
                let target = new.map(|base| if suffix.as_os_str().is_empty() { base.to_owned() } else { base.join(suffix) });
                let sequence = target.is_none().then(|| window.alloc_untitled_sequence());
                let id = {
                    let mut doc = state.document.borrow_mut();
                    doc.path = target.clone();
                    if let Some(path) = &target {
                        doc.disk.path = path.clone();
                    } else {
                        doc.disk = DocumentSnapshot::default();
                        doc.untitled_sequence = sequence;
                        doc.dirty = true;
                        doc.read_only = ReadOnlyState::default();
                    }
                    state.recovery_id.clone()
                };
                if let Some(path) = &target {
                    Self::sync_document_type(&state, path);
                } else {
                    window.send_command(&state, "setReadOnly", "0");
                    window.write_recovery_snapshot(&state);
                }
                window.update_tab_title(&state);
                window.sync_image_root(&state);
                if let Some(mut entry) = crate::data::recovery::read_recovery(&recovery_dir, &id) {
                    entry.save_format = Some(state.document.borrow().save_format());
                    entry.path = target.map(|p| p.to_string_lossy().into_owned());
                    entry.display_name = Some(window.tab_display_name(&state.document.borrow()));
                    let _ = save_recovery(&recovery_dir, &entry);
                }
                changed = true;
            }
            if changed {
                window.refresh_document_watcher();
            }
        }
    }

    fn create_markdown_from_sidebar(self: &Rc<Self>) {
        let Some(root) = self.workspace_root.borrow().clone() else {
            if let Some(open_folder) = self.window.lookup_action("openFolder") {
                open_folder.activate(None);
            }
            return;
        };
        // 工具栏按钮直接新建:用缺省名(同名自动加序号)。
        // directory 是「当前标签所在目录相对工作区根的路径」,建在工作区根下。
        let relative_dir = self.active_tab().and_then(|tab| {
            let document = tab.document.borrow();
            let path = document.path.as_deref()?;
            let relative = path.strip_prefix(&root).ok()?;
            Some(relative.parent().map(Path::to_string_lossy).map(|dir| dir.into_owned()).unwrap_or_default())
        });
        let relative_dir = relative_dir.unwrap_or_default();
        let result = crate::workspace::mutation::create_file(&root, &relative_dir, None, NewFileKind::Markdown);
        match result {
            Ok(path) => self.finish_workspace_file_creation(&root, path),
            Err(err) => self.set_status(&self.tr_fmt("创建文件失败：%@", &[&err])),
        }
    }

    /// 新建工作区文档(相对目录;空 = 根)。
    fn prompt_new_workspace_file(self: &Rc<Self>, root: &Path, dir_relative: &str, markdown: bool) {
        let root = root.to_path_buf();
        let dir_relative = dir_relative.to_string();
        let default_name = self.tr_text(if markdown { "未命名.md" } else { "未命名.txt" });
        let default_name = crate::workspace::mutation::suggested_name(&root, &dir_relative, &default_name);
        let this = self.clone();
        let kind = if markdown { NewFileKind::Markdown } else { NewFileKind::PlainText };
        // 用户输入的名字经 new_file_name 定形:已带 md/markdown/txt 就原样用,否则补扩展名;
        // 同名已存在时报错(对齐 macOS)。
        self.prompt_text_input(&self.tr_text("新建文件"), &default_name, move |name| {
            let relative_dir = if dir_relative.is_empty() {
                String::new()
            } else {
                format!("{dir_relative}/")
            };
            let result = crate::workspace::mutation::create_file(&root, &relative_dir, Some(&name), kind);
            match result {
                Ok(path) => {
                    let file_name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    this.set_status(&this.tr_fmt("已创建文件 %@", &[&file_name]));
                    this.finish_workspace_file_creation(&root, path);
                }
                Err(err) => this.set_status(&this.tr_fmt("创建文件失败：%@", &[&err])),
            }
        });
    }

    fn finish_workspace_file_creation(self: &Rc<Self>, root: &Path, path: PathBuf) {
        self.sidebar.set_workspace_root(Some(root.to_path_buf()));
        self.open_workspace_document(&path, None);
    }

    /// 新建工作区文件夹(相对目录;空 = 根)。
    fn prompt_new_workspace_folder(self: &Rc<Self>, root: &Path, dir_relative: &str) {
        let root = root.to_path_buf();
        let dir_relative = dir_relative.to_string();
        let this = self.clone();
        let initial = crate::workspace::mutation::suggested_name(&root, &dir_relative, &self.tr_text("新建文件夹"));
        self.prompt_text_input(&self.tr_text("新建文件夹"), &initial, move |name| {
            if name.is_empty() {
                return;
            }
            let relative_dir = if dir_relative.is_empty() {
                String::new()
            } else {
                format!("{dir_relative}/")
            };
            let name_for_status = name.clone();
            match crate::workspace::mutation::create_folder(&root, &relative_dir, &name) {
                Ok(_) => {
                    this.sidebar.set_workspace_root(Some(root.to_path_buf()));
                    this.set_status(&this.tr_fmt("已创建文件夹 %@", &[&name_for_status]));
                }
                Err(err) => this.set_status(&this.tr_fmt("创建文件夹失败：%@", &[&err])),
            }
        });
    }

    /// 重命名工作区条目(Entry 预填当前名)。
    fn prompt_rename_entry(self: &Rc<Self>, root: &Path, relative: &str) {
        let root = root.to_path_buf();
        let relative = relative.to_string();
        let this = self.clone();
        let current_name = relative
            .rsplit('/')
            .next()
            .unwrap_or(relative.as_str())
            .to_string();
        let current_name_for_check = current_name.clone();
        self.prompt_text_input(&self.tr_text("重命名"), &current_name, move |name| {
            if name.is_empty() || name == current_name_for_check {
                return;
            }
            let old_abs = root.join(&relative);
            match crate::workspace::mutation::rename_entry(&root, &relative, &name) {
                Ok(new_relative) => {
                    let new_abs = root.join(&new_relative);
                    this.sidebar.set_workspace_root(Some(root.to_path_buf()));
                    this.sync_tabs_after_rename(&old_abs, &new_abs);
                    let name = new_abs.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                    this.set_status(&this.tr_fmt("已重命名为 %@", &[&name]));
                }
                Err(err) => this.set_status(&this.tr_fmt("重命名失败：%@", &[&err])),
            }
        });
    }

    /// 删除确认(文件 remove/文件夹递归)。
    fn confirm_delete_entry(self: &Rc<Self>, root: &Path, target: &crate::ui::sidebar::ContextTarget) {
        use crate::ui::sidebar::ContextTarget;
        let (relative, detail): (&String, String) = match target {
            ContextTarget::File(relative) => (relative, String::new()),
            ContextTarget::Folder(relative) => (relative, self.tr_text("文件夹将连同内容一起删除。")),
            ContextTarget::Root => return,
        };
        let root = root.to_path_buf();
        let relative = relative.clone();
        let dialog = gtk::Dialog::builder()
            .title(self.tr_text("删除"))
            .transient_for(&self.window)
            .modal(true)
            .default_width(360)
            .build();
        dialog.add_button(&self.tr_text("取消"), gtk::ResponseType::Cancel);
        dialog.add_button(&self.tr_text("删除"), gtk::ResponseType::Apply);
        let label = gtk::Label::builder()
            .label(self.tr_fmt("确定删除 %@？%@", &[&relative, &detail]))
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(16)
            .margin_end(16)
            .build();
        dialog.content_area().append(&label);
        let this = self.clone();
        let relative = relative.to_string();
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Apply {
                match crate::workspace::mutation::delete_entry(&root, &relative) {
                    Ok(_) => {
                        this.sync_workspace_change(&root.join(&relative), None);
                        this.sidebar.set_workspace_root(Some(root.to_path_buf()));
                        this.set_status(&this.tr_fmt("已删除 %@", &[&relative]));
                    }
                    Err(err) => this.set_status(&this.tr_fmt("删除失败：%@", &[&err])),
                }
            }
            dialog.close();
        });
        dialog.present();
    }

    /// 保存全部:遍历脏标签逐个发起保存;未命名文档走另存为(逐个弹框)。
    /// 保存为异步闭环,这里统计请求状态而非落盘结果(落盘失败各自报状态栏)。
    fn save_all_tabs(self: &Rc<Self>) {
        let states: Vec<_> = self.tab_states.borrow().clone();
        let mut requested = 0usize;
        let mut prompted = 0usize;
        let mut clean = 0usize;
        for state in &states {
            let dirty = state.document.borrow().dirty;
            let has_path = state.document.borrow().path.is_some();
            if !dirty {
                clean += 1;
                continue;
            }
            if has_path {
                self.save_tab(state);
                requested += 1;
            } else {
                self.save_tab(state);
                prompted += 1;
            }
        }
        let mut parts = Vec::new();
        if requested > 0 {
            parts.push(self.tr_fmt("已请求保存 %d 个", &[&requested]));
        }
        if prompted > 0 {
            parts.push(self.tr_fmt("%d 个新文档请逐个选择保存位置", &[&prompted]));
        }
        if clean > 0 && requested == 0 && prompted == 0 {
            parts.push(self.tr_fmt("%d 个文档均无更改", &[&clean]));
        }
        if parts.is_empty() {
            parts.push(self.tr_text("没有打开的文档"));
        }
        self.set_status(&self.tr_fmt("保存全部：%@", &[&parts.join("; ")]));
    }

    fn show_about_dialog(self: &Rc<Self>) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
        content.set_margin_start(20);
        content.set_margin_end(20);
        content.set_margin_top(4);
        content.set_margin_bottom(16);
        // 直接使用随程序嵌入的图标，开发构建和未刷新图标缓存的桌面也能显示。
        let png = glib::Bytes::from_static(include_bytes!("../../resources/icon/markleaf-256.png"));
        let stream = gio::MemoryInputStream::from_bytes(&png);
        let icon = match gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, 224, 224, true, gio::Cancellable::NONE) {
            Ok(pixbuf) => gtk::Image::from_pixbuf(Some(&pixbuf)),
            Err(_) => gtk::Image::from_icon_name(crate::app::APP_ID),
        };
        icon.set_pixel_size(112);
        icon.set_margin_bottom(2);
        content.append(&icon);

        let name = gtk::Label::new(None);
        name.set_markup(r#"<span font_family="serif" size="xx-large" weight="bold">MarkLeaf</span>"#);
        content.append(&name);
        let description = gtk::Label::new(None);
        description.set_markup(r#"<span font_family="serif" size="large">Markdown without Distraction</span>"#);
        description.set_wrap(true);
        description.set_justify(gtk::Justification::Center);
        description.add_css_class("dim-label");
        content.append(&description);

        let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        separator.set_halign(gtk::Align::Center);
        separator.set_width_request(180);
        separator.set_margin_top(6);
        separator.set_margin_bottom(8);
        content.append(&separator);
        let version = crate::data::updates::CURRENT_VERSION;
        let label = match crate::data::updates::current_build() {
            Some(build) => self.tr_fmt("版本 %@（构建 %@）", &[&version, &build]),
            None => self.tr_fmt("版本 %@", &[&version]),
        };
        content.append(&gtk::Label::new(Some(&label)));
        content.append(&gtk::Label::new(Some(&self.tr_fmt("由 %@ 制作", &[&"fcz & NaBian"]))));
        let homepage = gtk::LinkButton::with_label(
            "https://github.com/zhuanshunjishi2017/markleaf",
            &self.tr_text("GitHub 仓库"),
        );
        homepage.set_halign(gtk::Align::Center);
        content.append(&homepage);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        let dialog = adw::Dialog::builder()
            .title(self.tr_text("关于 MarkLeaf"))
            .content_width(300)
            .child(&toolbar)
            .build();
        dialog.present(Some(&self.window));
    }

    fn save_active_tab_as(self: &Rc<Self>) {
        if let Some(state) = self.active_tab() {
            self.run_save_as_dialog(&state);
        }
    }

    /// 链接打开:http(s)/mailto 走系统浏览器;相对路径按文档目录解析,
    /// Markdown/纯文本在工作区内打开为新标签,其余交给系统默认应用。
    fn open_link(self: &Rc<Self>, url: &str) {
        let lower = url.to_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("mailto:")
        {
            open_uri(url);
            return;
        }
        // 相对/绝对本地路径:先按文档所在目录解析,再回退工作区目录。
        let Some(state) = self.active_tab() else { return };
        let document_dir = state
            .document
            .borrow()
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()));
        let workspace = self.workspace_root.borrow().clone();
        let candidates = [
            document_dir.as_ref().map(|d| d.join(url)),
            workspace.as_ref().map(|w| w.join(url)),
        ];
        for candidate in candidates.iter().flatten() {
            if candidate.is_file() {
                let ext = candidate
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if ext == "md" || ext == "markdown" || ext == "txt" {
                    self.open_document_in_tab(candidate);
                } else {
                    open_uri(&candidate.to_string_lossy());
                }
                return;
            }
        }
        open_uri(url);
    }

    // ---- 剪贴板 ----

    /// 「拷贝」「拷贝为」与「剪切」:请内核导出选区,按模式写进系统剪贴板。
    /// 剪切在复制之后删除选区;只读文档只复制、不删除(与两端一致)。
    fn copy_selection_as(self: &Rc<Self>, mode: CopyMode, cut: bool) {
        let Some(state) = self.active_tab() else { return };
        let state_for_cut = state.clone();
        self.request_selection_export(&state, move |this, result| {
            let Ok(export) = result else {
                this.set_status(&this.tr_text("剪贴板操作失败"));
                return;
            };
            let Some(content) = copy_content(mode, &export) else {
                this.set_status(&this.tr_text("当前没有可复制的文本"));
                return;
            };
            if !this.write_clipboard(&content) {
                this.set_status(&this.tr_text("剪贴板操作失败"));
                return;
            }
            if cut && !state_for_cut.command_state.borrow().read_only() {
                this.send_command(&state_for_cut, "deleteSelection", "");
            }
            let status = match mode {
                CopyMode::Formatted => this.tr_text("已复制格式化内容"),
                CopyMode::Html => this.tr_text("已复制 HTML"),
                CopyMode::Markdown | CopyMode::PlainText => this.tr_text("已复制"),
            };
            this.set_status(&status);
        });
    }

    /// 复制链接地址:光标所在链接的地址写进剪贴板(地址取自内核最近的命令状态)。
    fn copy_link_address(self: &Rc<Self>) {
        let Some(href) = self.command_state().and_then(|state| state.link_href().map(str::to_string)) else { return };
        self.copy_text_to_clipboard(&href);
    }

    /// 把复制内容写进系统剪贴板:带 HTML 时与纯文本并列提供(text/html),其余只写纯文本。
    fn write_clipboard(&self, content: &CopyContent) -> bool {
        let clipboard = self.window.clipboard();
        let text = gdk::ContentProvider::for_value(&content.text.to_value());
        let provider = match &content.html {
            Some(html) => gdk::ContentProvider::new_union(&[
                text,
                gdk::ContentProvider::for_bytes("text/html", &glib::Bytes::from(html.as_bytes())),
            ]),
            None => text,
        };
        clipboard.set_content(Some(&provider)).is_ok()
    }

    /// 请内核导出当前选区(exportSelection → selectionExport)。回包或超时(10 秒)时调用 `done`。
    fn request_selection_export(
        self: &Rc<Self>,
        state: &Rc<TabState>,
        done: impl FnOnce(Rc<AppWindow>, Result<SelectionExport, ()>) + 'static,
    ) {
        let request_id = format!("selection-{}", self.selection_export_seq.get() + 1);
        self.selection_export_seq.set(self.selection_export_seq.get() + 1);
        self.selection_export_requests.borrow_mut().insert(request_id.clone(), Box::new(done));
        let document_id = state.document.borrow().document_id.clone();
        state.webview.post_to_editor(&HostMessage::command_with_request(
            &document_id,
            0,
            serde_json::json!({ "command": "exportSelection" }),
            Some(&request_id),
        ));
        let this = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(10), move || {
            if let Some(done) = this.selection_export_requests.borrow_mut().remove(&request_id) {
                done(this.clone(), Err(()));
            }
        });
    }

    /// 菜单与右键菜单的「粘贴」「粘贴为纯文本」:作用于当前标签。
    fn paste_into_active(self: &Rc<Self>, plain_only: bool) {
        let Some(state) = self.active_tab() else { return };
        self.paste_clipboard_into(state, plain_only);
    }

    /// 粘贴到指定标签。读剪贴板是异步的,读完时用户可能已经切换了标签,所以一开始就定下标签。
    /// 只读文档不粘贴。
    ///
    /// 「粘贴为纯文本」只读纯文本(可视模式仍按 Markdown 解析)。「粘贴」在源码模式下先取文本、
    /// 按字面插入;其余情况按优先级:文件管理器复制的文件 > 位图 > 文本或 HTML。
    fn paste_clipboard_into(self: &Rc<Self>, state: Rc<TabState>, plain_only: bool) {
        if state.command_state.borrow().read_only() {
            return;
        }
        let clipboard = self.window.clipboard();
        let request = PasteRequest {
            kinds: clipboard_kinds(&clipboard),
            source_mode: state.command_state.borrow().source_mode(),
            plain_only,
        };
        // 源码模式先取文本;取不到(剪贴板里只有图片)再按「粘贴」的优先级往下走。
        if plain_only || (request.source_mode && request.kinds.text) {
            let (this, state) = (self.clone(), state.clone());
            read_clipboard_plain(&clipboard, move |read| match read {
                ClipboardRead::TimedOut => this.clipboard_read_timed_out(),
                ClipboardRead::Read(plain) => {
                    if !request.source_mode || paste_command(true, plain.as_deref(), None).is_some() {
                        this.finish_paste(&state, request, plain, None);
                    } else {
                        this.paste_from_stage(&state, request, PasteStage::Files);
                    }
                }
            });
            return;
        }
        self.paste_from_stage(&state, request, PasteStage::Files);
    }

    /// 剪贴板的主人不回应:与等内核回包超时说同一句。
    fn clipboard_read_timed_out(self: &Rc<Self>) {
        self.set_status(&self.tr_text("剪贴板操作失败"));
    }

    /// 「粘贴」的后几个阶段:先看文件,再看位图,最后读文本(可视模式下连同 HTML)。
    /// 前一阶段读不出东西就落到下一阶段;读到一半等不下去(剪贴板的主人不回应)就收场。
    fn paste_from_stage(self: &Rc<Self>, state: &Rc<TabState>, request: PasteRequest, stage: PasteStage) {
        let clipboard = self.window.clipboard();
        match stage {
            PasteStage::Files if request.kinds.files => {
                let (this, state) = (self.clone(), state.clone());
                read_clipboard(
                    |done| {
                        clipboard.read_value_async(
                            gdk::FileList::static_type(),
                            glib::Priority::DEFAULT,
                            None::<&gio::Cancellable>,
                            move |result| done(result.ok().map(|value| file_list_paths(&value))),
                        )
                    },
                    move |read| match read {
                        ClipboardRead::TimedOut => this.clipboard_read_timed_out(),
                        ClipboardRead::Read(paths) => match paths {
                            Some(paths) if !paths.is_empty() => this.paste_copied_files(&state, paths),
                            _ => this.paste_from_stage(&state, request, PasteStage::Bitmap),
                        },
                    },
                );
            }
            PasteStage::Bitmap if request.kinds.bitmap => {
                let (this, state) = (self.clone(), state.clone());
                read_clipboard(
                    |done| clipboard.read_texture_async(None::<&gio::Cancellable>, move |result| done(result.ok().flatten())),
                    move |read| match read {
                        ClipboardRead::TimedOut => this.clipboard_read_timed_out(),
                        ClipboardRead::Read(Some(texture)) => this.paste_bitmap(&state, &texture),
                        ClipboardRead::Read(None) => this.paste_from_stage(&state, request, PasteStage::Text),
                    },
                );
            }
            PasteStage::Files => self.paste_from_stage(state, request, PasteStage::Bitmap),
            PasteStage::Bitmap | PasteStage::Text => {
                let (this, state) = (self.clone(), state.clone());
                // 只有可视模式下的「粘贴」用得上 HTML:源码模式与「粘贴为纯文本」只取文本。
                let wants_html = !request.source_mode && !request.plain_only && request.kinds.html;
                let html_clipboard = clipboard.clone();
                read_clipboard_plain(&clipboard, move |read| {
                    let ClipboardRead::Read(plain) = read else {
                        this.clipboard_read_timed_out();
                        return;
                    };
                    if !wants_html {
                        this.finish_paste(&state, request, plain, None);
                        return;
                    }
                    let (this, state) = (this.clone(), state.clone());
                    read_clipboard(
                        |done| {
                            html_clipboard.read_async(
                                &["text/html"],
                                glib::Priority::DEFAULT,
                                None::<&gio::Cancellable>,
                                move |result| done(result.ok().map(|(stream, _mime)| stream)),
                            )
                        },
                        move |read| match read {
                            // 文字已经读到了:HTML 读不到、等不到,都按只有文字粘贴。
                            ClipboardRead::Read(None) | ClipboardRead::TimedOut => this.finish_paste(&state, request, plain, None),
                            ClipboardRead::Read(Some(stream)) => {
                                let (this, state) = (this.clone(), state.clone());
                                read_clipboard(
                                    |done| {
                                        stream.read_bytes_async(
                                            MAX_CLIPBOARD_HTML_BYTES,
                                            glib::Priority::DEFAULT,
                                            None::<&gio::Cancellable>,
                                            move |bytes| done(bytes.ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())),
                                        )
                                    },
                                    move |read| {
                                        let html = match read {
                                            ClipboardRead::Read(html) => html,
                                            ClipboardRead::TimedOut => None,
                                        };
                                        this.finish_paste(&state, request, plain, html);
                                    },
                                );
                            }
                        },
                    );
                });
            }
        }
    }

    /// 剪贴板读完了:按策略决定发给内核的命令;没有可粘贴的内容就在状态栏说明。
    fn finish_paste(self: &Rc<Self>, state: &Rc<TabState>, request: PasteRequest, plain: Option<String>, html: Option<String>) {
        match paste_command(request.source_mode, plain.as_deref(), html.as_deref()) {
            Some(command) => self.execute_paste(state, request.source_mode, command),
            None => self.set_status(&self.tr_text("剪贴板中没有可粘贴的内容")),
        }
    }

    /// 发粘贴命令并等内核回包:内核会说明结果是按 Markdown、富文本还是纯文本粘贴的
    /// (也可能拒收),状态栏据此报;10 秒不回包按剪贴板操作失败处理。
    fn execute_paste(self: &Rc<Self>, state: &Rc<TabState>, source_mode: bool, command: PasteCommand) {
        let request_id = format!("command-{}", self.command_request_seq.get() + 1);
        self.command_request_seq.set(self.command_request_seq.get() + 1);
        self.paste_requests.borrow_mut().insert(
            request_id.clone(),
            PastePending { source_mode, requests_formatted: command.requests_formatted() },
        );
        let document_id = state.document.borrow().document_id.clone();
        state.webview.post_to_editor(&HostMessage::command_with_request(
            &document_id,
            0,
            command.payload(),
            Some(&request_id),
        ));
        let this = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(10), move || {
            if this.paste_requests.borrow_mut().remove(&request_id).is_some() {
                this.set_status(&this.tr_text("剪贴板操作失败"));
            }
        });
    }

    /// 粘贴命令的回包对应的状态栏提示。
    fn show_paste_status(self: &Rc<Self>, status: PasteStatus) {
        let text = match status {
            PasteStatus::Failed => self.tr_text("无法粘贴剪贴板内容"),
            PasteStatus::Markdown => self.tr_text("已粘贴 Markdown"),
            PasteStatus::Normalized => self.tr_text("已粘贴 Markdown，并转换了不兼容的格式"),
            PasteStatus::PlainTextWithReason(reason) => self.tr_fmt("已作为纯文本粘贴：%@", &[&reason]),
            PasteStatus::PlainTextFallback => self.tr_text("Markdown 格式不兼容，已作为纯文本粘贴"),
            PasteStatus::Formatted => self.tr_text("已粘贴格式化内容"),
            PasteStatus::PlainText => self.tr_text("已粘贴纯文本"),
        };
        self.set_status(&text);
    }

    /// 粘贴从文件管理器复制的文件:其中的图片批量插入,其余文件忽略;全部插完报插入的张数。
    fn paste_copied_files(self: &Rc<Self>, state: &Rc<TabState>, paths: Vec<PathBuf>) {
        let images = pasted_images(paths);
        if images.is_empty() {
            self.set_status(&self.tr_text("未找到可插入的图片"));
            return;
        }

        self.insert_image_files(state, &images, false);
    }

    /// 粘贴剪贴板里的位图:存成 PNG(文件名 clipboard-日期-时间)放进文档目录的 assets/,
    /// 文档未保存或设置指定了默认目录时放进图片默认目录,再插入引用(对齐 macOS importClipboardImage)。
    fn paste_bitmap(self: &Rc<Self>, state: &Rc<TabState>, texture: &gdk::Texture) {
        if state.command_state.borrow().read_only() {
            return;
        }
        let document_path = state.document.borrow().path.clone();
        let (directory, options) = {
            let settings = self.settings.borrow();
            // 设置是拷到 assets 而文档已保存:文档目录下的 assets;否则是图片默认目录。
            let assets = settings.clipboard_image_copied_to_assets().then(|| {
                document_path.as_deref().and_then(|path| path.parent()).map(|dir| dir.join("assets"))
            }).flatten();
            (assets.unwrap_or_else(|| settings.clipboard_image_default_directory()), settings.image_path_options())
        };
        let saved = (|| -> Result<PathBuf, String> {
            std::fs::create_dir_all(&directory).map_err(|err| err.to_string())?;
            let stamp = glib::DateTime::now_local()
                .and_then(|now| now.format("%Y%m%d-%H%M%S"))
                .map(|text| text.to_string())
                .unwrap_or_default();
            // 同一秒里连着粘贴两张也不互相覆盖:重名时自动编号。
            let target = unique_target(&directory, Path::new(&format!("clipboard-{stamp}.png")));
            let path = target.to_str().ok_or_else(|| format!("{}: not valid UTF-8", directory.display()))?;
            texture.save_to_png(path).map_err(|err| err.to_string())?;
            Ok(target)
        })();
        match saved {
            Ok(target) => {
                let markdown = markdown_reference_path(&target, document_path.as_deref(), options);
                self.send_command(state, "insertImage", &insert_image_text(&markdown));
                self.set_status(&self.tr_text("图片已插入文档"));
            }
            Err(err) => alert(&self.window, &self.tr_fmt("保存剪贴板图片失败：%@", &[&err]), &self.language()),
        }
    }

    // ---- 拖放 ----

    /// 拖入文件的放置目标,每个标签的 WebView 上一个。只认文件列表(文件管理器拖出来的
    /// `x-special/gnome-copied-files` / `text/uri-list`),文字和页面内部的拖动照旧归 WebKit。
    ///
    /// 挂在捕获阶段:WebKit 自己的放置目标注册在先,排在它后面的话文件会被它接走,
    /// 内核只发来一条不带路径的 dropFiles。实测(GTK 4.22)两种阶段都接得到;
    /// 更早的 GTK 按控制器的先后处理放置事件,只有捕获阶段排在前面。
    fn attach_drop_target(self: &Rc<Self>, state: &Rc<TabState>) {
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = Rc::downgrade(self);
        let weak_state = Rc::downgrade(state);
        target.connect_drop(move |_target, value, _x, _y| {
            let paths = file_list_paths(value);
            let (Some(this), Some(state)) = (this.upgrade(), weak_state.upgrade()) else { return false };
            if paths.is_empty() {
                return false;
            }
            this.handle_dropped_files(&state, paths);
            true
        });
        state.webview.widget().add_controller(target);
    }

    /// 拖到编辑器上的文件(对齐 macOS EditorDropPolicy):图片按「文件图片」设置插入,
    /// Markdown 与纯文本文档在新标签打开,其余扩展名不处理。
    fn handle_dropped_files(self: &Rc<Self>, state: &Rc<TabState>, paths: Vec<PathBuf>) {
        let classified = classify(paths);
        // 只读文档不插入图片(内核也会拒收),免得白拷一份到 assets。
        if !state.command_state.borrow().read_only() {
            self.insert_image_files(state, &classified.images, false);
        }
        for document in classified.documents {
            self.open_document_in_tab(&document);
        }
    }

    /// 可导入的图片在文件对话框里归成一组(下拉里显示为「图片」)。
    fn image_filters(&self) -> gio::ListStore {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&self.tr_text("图片")));
        for extension in IMPORT_EXTENSIONS {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        filters
    }

    /// 插入本地图片(`change` 为假)或更换选中的图片:文件对话框选图,交给
    /// [`Self::insert_image_files`] 导入(对齐两端)。
    ///
    /// 文件对话框与对话框一样会抢走编辑器的键盘焦点,所以同样带着选区看护:不布防的话
    /// 内核收到 changeImage 时选区已经塌缩,找不到要更换的图片。命令作用于发起时的那个标签。
    fn pick_local_image(self: &Rc<Self>, change: bool) {
        let Some(state) = self.active_tab() else { return };
        let dialog = gtk::FileDialog::builder().title(self.tr_text(if change { "更换图片" } else { "插入图片" })).build();
        dialog.set_filters(Some(&self.image_filters()));
        let this = self.clone();
        let guard = self.selection_guard();
        (guard.arm)();
        let document_id = state.document.borrow().document_id.clone();
        let insert = move |paths: Vec<PathBuf>| {
            guard.close(&this.window);
            if !this.tab_is_open(&state) || state.document.borrow().document_id != document_id
                || state.document.borrow().read_only.read_only {
                return;
            }
            this.insert_image_files(&state, &paths, change);
        };
        if change {
            dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |result| {
                insert(result.ok().and_then(|file| file.path()).into_iter().collect());
            });
        } else {
            dialog.open_multiple(Some(&self.window), None::<&gio::Cancellable>, move |result| {
                let paths = result.map(|files| files.iter::<gio::File>().flatten()
                    .filter_map(|file| file.path()).collect()).unwrap_or_default();
                insert(paths);
            });
        }
    }

    // 多张图片必须在一次编辑事务里插入，否则节点选区会让后一张替换前一张。
    fn insert_image_files(self: &Rc<Self>, state: &Rc<TabState>, sources: &[PathBuf], change: bool) {
        if sources.is_empty() || state.document.borrow().read_only.read_only { return; }
        let document_path = state.document.borrow().path.clone();
        let (placement, options) = {
            let settings = self.settings.borrow();
            (settings.image_placement(), settings.image_path_options())
        };
        let mut paths = Vec::new();
        let mut unsaved = false;
        let mut error = None;
        for source in sources {
            match import_image(source, document_path.as_deref(), placement, options) {
                Ok(image) => {
                    unsaved |= image.unsaved_fallback;
                    paths.push(image.markdown);
                }
                Err(ImportError::UnsupportedFormat) => error = Some(self.tr_text("不支持此图片格式")),
                Err(ImportError::Read(err)) | Err(ImportError::Copy(err)) => {
                    error = Some(self.tr_fmt("复制图片失败：%@", &[&err]));
                }
            }
        }
        let count = paths.len();
        let (command, text) = match paths.as_slice() {
            [] => {
                if let Some(message) = error { self.set_status(&message); }
                return;
            }
            [path] if change => ("changeImage", path.clone()),
            [path] => ("insertImage", insert_image_text(path)),
            _ => ("insertImages", serde_json::json!(paths).to_string()),
        };
        let this = self.clone();
        self.send_command_with_result(state, command, &text, move |success| {
            let status = if !success {
                this.tr_text("未能插入图片")
            } else if let Some(message) = error {
                format!("{} · {message}", this.tr_fmt("已插入 %d 张图片", &[&count]))
            } else if change {
                this.tr_text("图片已更换")
            } else if unsaved {
                this.tr_text("文档未保存，无法复制到 .assets 目录，图片将引用原位置")
            } else if count > 1 {
                this.tr_fmt("已插入 %d 张图片", &[&count])
            } else {
                this.tr_text("图片已插入文档")
            };
            this.set_status(&status);
        });
    }

    /// 插入来自互联网的图片:输入 http/https 地址,只写入引用、不下载(对齐两端)。
    fn prompt_image_url(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let heading = self.tr_text("插入来自互联网的图片");
        let body = self.tr_text("请输入图片URL：");
        let confirm = self.tr_text("插入");
        let lang = self.lang();
        let prompt = Prompt::new(&heading, "", &lang)
            .body(&body)
            .hint("https://example.com/image.png")
            .confirm_label(&confirm)
            .accept(is_http_url);
        let this = self.clone();
        let unsupported = self.tr_text("仅支持 http/https 图片地址");
        let guard = self.selection_guard();
        prompt_text(&self.window, prompt, &guard, move |url| {
            // 「插入」只在地址合法时可用;这里与两端一样再拦一次。
            if !is_http_url(&url) {
                alert(&this.window, &unsupported, &this.language());
                return;
            }
            let on_result = this.clone();
            this.send_command_with_result(&state, "insertImage", &insert_image_text(&url), move |success| {
                on_result.set_status(&on_result.tr_text(if success { "图片已插入文档" } else { "未能插入图片" }));
            });
        });
    }

    /// 将选中的图片另存为(对齐两端):先读出原始数据(本地文件直接读,网络图片经页面
    /// 的网络进程下载),按文件头识别出格式后弹出保存对话框。
    fn save_image_as(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let context = state.command_state.borrow().clone();
        if !context.image_selected() {
            return;
        }
        let Some(source) = context.image_source().map(str::to_string) else { return };
        let document_path = state.document.borrow().path.clone();
        let this = self.clone();
        // 读文件对话框与对话框一样会抢焦点:先布防,读完(或弹出保存框前后)再收防。
        let guard = self.selection_guard();
        (guard.arm)();
        let limits = DownloadLimits { max_bytes: MAX_ORIGINAL_BYTES, timeout: std::time::Duration::from_secs(30) };
        // 来源分类放在闭包之外:闭包按值拿着标签与图片地址,下面还要用它们发下载。
        let kind = image_source(&source, document_path.as_deref());
        let guarded_state = state.clone();
        let finish = move |result: Result<ImageOriginal, ImageReadFailure>| {
            // 读数据期间布的防到此为止。
            (guard.release)();
            // 下载要等:期间用户若换了选中的图片或标签,这次另存为作废。
            if !this.still_shows_image(&guarded_state, &source) {
                guard.close(&this.window);
                return;
            }
            match result {
                // 保存框自己重新布防,关闭时收防并交还焦点。
                Ok(original) => this.pick_image_destination(&source, original),
                Err(failure) => {
                    // 没有后续对话框了:收尾,把焦点交还编辑器。
                    guard.close(&this.window);
                    log::warn!("[image] 图片另存为失败:{failure:?}");
                    let detail = this.image_read_failure(&failure);
                    alert(&this.window, &this.tr_fmt("图片另存为失败：%@", &[&detail]), &this.language());
                }
            }
        };
        match kind {
            ImageSource::Remote(url) => state.webview.download(&url, limits, move |result| {
                // 下载本身的失败是下载错误;下到了但不是图片,是读取错误。
                finish(match result {
                    Err(error) => Err(ImageReadFailure::Download(error)),
                    Ok(data) => finish_original(data).map_err(ImageReadFailure::Read),
                })
            }),
            ImageSource::Local(path) => {
                finish(read_local_original(&path).and_then(finish_original).map_err(ImageReadFailure::Read))
            }
            ImageSource::Unavailable => finish(Err(ImageReadFailure::Read(ReadError::Unavailable))),
        }
    }

    /// 另存为的目标还在不在:标签仍是活动标签,选中的仍是那张图片。
    fn still_shows_image(self: &Rc<Self>, state: &Rc<TabState>, source: &str) -> bool {
        match self.active_tab() {
            Some(active) if Rc::ptr_eq(&active, state) => {}
            _ => return false,
        }
        state.command_state.borrow().image_source() == Some(source)
    }

    /// 读原始数据失败时给用户看的一句(系统错误用它自己的话)。
    fn image_read_failure(&self, failure: &ImageReadFailure) -> String {
        match failure {
            ImageReadFailure::Read(ReadError::Unavailable) => self.tr_text("不支持此图片来源"),
            ImageReadFailure::Read(ReadError::Io(err)) => err.to_string(),
            ImageReadFailure::Read(ReadError::TooLarge) => self.tr_text("图片超过 64 MiB 大小限制。"),
            ImageReadFailure::Read(ReadError::UnsupportedFormat) => self.tr_text("不支持此图片格式"),
            ImageReadFailure::Download(DownloadError::TooLarge) => self.tr_text("图片超过 64 MiB 大小限制。"),
            ImageReadFailure::Download(DownloadError::TimedOut) => self.tr_text("下载原始图片超时，请稍后重试。"),
            ImageReadFailure::Download(DownloadError::Failed(detail)) => {
                format!("{}({detail})", self.tr_text("下载原始图片失败"))
            }
        }
    }

    /// 另存为的保存对话框:文件类型限定为识别出的格式,初始文件名取自图片地址。
    fn pick_image_destination(self: &Rc<Self>, source: &str, original: ImageOriginal) {
        let dialog = gtk::FileDialog::builder().title(self.tr_text("将图片另存为")).build();
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(original.kind.extension.to_uppercase().as_str()));
        filter.add_suffix(original.kind.extension);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        // 只给文件名:给成路径的话,选择框会把落点定到那个路径所在的目录。
        dialog.set_initial_name(Some(&suggested_image_name(source, original.kind)));
        let this = self.clone();
        let saved = self.tr_text("图片已另存为");
        let guard = self.selection_guard();
        (guard.arm)();
        dialog.save(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            guard.close(&this.window);
            let Ok(file) = result else { return };
            let Some(path) = file.path() else { return };
            match write_bytes_atomically(&path, &original.data) {
                Ok(()) => this.set_status(&saved),
                Err(err) => {
                    let detail = this.tr_fmt("图片另存为失败：%@", &[&err]);
                    alert(&this.window, &detail, &this.language());
                }
            }
        });
    }

    /// 将选中的 Mermaid 图表另存为图片(对齐两端 saveMermaidAs):先问格式(PNG 2× 或 SVG),
    /// 再开保存框,然后请内核把选中的图表渲染出来,校验后写盘。
    /// GTK 4.14 的保存框没有放格式下拉框的附件区,所以格式在保存框之前问。
    fn save_mermaid_as(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let context = state.command_state.borrow();
        // 与内核的命令规则同一个前提:选中了图表,而且已经渲染出图。
        if !context.mermaid_selected() || !context.mermaid_rendered() {
            return;
        }
        let revision = state.session.borrow().confirmed_revision();
        drop(context);
        let this = self.clone();
        let guarded = state.clone();
        // 对话框会抢走编辑器的键盘焦点:弹出前布防选区看护,关闭时收防并交还焦点。
        // 保存框自己另开一份看护(编号不同),这里的收防不会撤掉它的。
        let guard = self.selection_guard();
        (guard.arm)();
        let on_closed = guard.clone();
        let window = self.window.clone();
        let dialog = adw::MessageDialog::builder()
            .heading(self.tr_text("将图表另存为图片"))
            .transient_for(&self.window)
            .modal(true)
            .build();
        // 响应 id 就是格式的内核名;按钮上的字是格式名,不翻译。
        for format in crate::documents::mermaid_export::DIAGRAM_FORMATS {
            dialog.add_response(format.kernel_name(), &mermaid_format_label(format));
        }
        dialog.add_response("cancel", &self.tr_text("取消"));
        dialog.set_close_response("cancel");
        // MessageDialog 是 gtk::Window 的子类(不是 adw::Dialog),没有 closed 信号;选了哪个按钮、
        // 按了 Esc、点掉了窗口,都会走到 response:在这里收防并交还焦点。
        dialog.connect_response(None, move |dialog, response| {
            dialog.close();
            on_closed.close(&window);
            let Some(format) = mermaid_format_of_response(response) else { return };
            // 问格式期间换了标签或改了文档:这次另存为作废(图表属于原来的那一刻)。
            if !this.tab_is_active(&guarded) || guarded.session.borrow().confirmed_revision() != revision {
                return;
            }
            this.pick_diagram_destination(&guarded, format, revision);
        });
        dialog.present();
    }

    /// 「图表另存为」的保存框:文件类型限定为所选格式,初始文件名 diagram.<扩展名>。
    /// 确认之后活动标签与修订号都没变、落点的扩展名与格式相符,才请内核出图。
    fn pick_diagram_destination(
        self: &Rc<Self>,
        state: &Rc<TabState>,
        format: crate::documents::mermaid_export::DiagramFormat,
        revision: i64,
    ) {
        let dialog = gtk::FileDialog::builder().title(self.tr_text("将图表另存为图片")).build();
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&mermaid_format_label(format)));
        filter.add_suffix(format.kernel_name());
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&filter));
        // 只给文件名:给成路径的话,选择框会把落点定到那个路径所在的目录。
        dialog.set_initial_name(Some(&format.suggested_name()));
        let this = self.clone();
        let guarded = state.clone();
        // 保存框自己重新布防,关闭时收防并交还焦点。
        let guard = self.selection_guard();
        (guard.arm)();
        dialog.save(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            guard.close(&this.window);
            let Ok(file) = result else { return };
            let Some(path) = file.path() else { return };
            // 选文件期间换了标签或改了文档:图表可能已经不是那一张,静默作废(与两端一致)。
            if !this.tab_is_active(&guarded) || guarded.session.borrow().confirmed_revision() != revision {
                return;
            }
            // 不能在用户确认过的文件名下默默写出另一种格式。
            if !format.extension_matches(&path) {
                alert(&this.window, &this.tr_text("文件扩展名与所选图片格式不一致，请重新导出"), &this.language());
                return;
            }
            this.request_mermaid_image(&guarded, format, revision, path);
        });
    }

    /// 请内核把选中的图表渲染成 `format`(exportMermaidImage → mermaidImageExport)。
    /// 回包或超时(30 秒)时写盘;`Err` 的文案见 [`mermaid_export_failure_text`]。
    fn request_mermaid_image(
        self: &Rc<Self>,
        state: &Rc<TabState>,
        format: crate::documents::mermaid_export::DiagramFormat,
        revision: i64,
        path: PathBuf,
    ) {
        let request_id = format!("mermaid-{}", self.mermaid_export_seq.get() + 1);
        self.mermaid_export_seq.set(self.mermaid_export_seq.get() + 1);
        let guarded = state.clone();
        let done: MermaidExportCallback = Box::new(move |this, result| {
            // 出图期间换了标签:这张图属于原来的标签,不再写盘(与两端一致)。
            if !this.tab_is_active(&guarded) || guarded.session.borrow().confirmed_revision() != revision {
                return;
            }
            match result {
                Ok(image) => match crate::documents::images::write_bytes_atomically(&path, &image.data) {
                    Ok(()) => this.set_status(&this.tr_text("图片已另存为")),
                    Err(err) => {
                        let detail = this.tr_fmt("图片另存为失败：%@", &[&err]);
                        alert(&this.window, &detail, &this.language());
                    }
                },
                Err(error) => {
                    log::warn!("[mermaid] 图表另存为失败:{error:?}");
                    alert(&this.window, &mermaid_export_failure_text(&this.lang(), &error), &this.language());
                }
            }
        });
        self.mermaid_export_requests.borrow_mut().insert(request_id.clone(), (format, done));
        let document_id = state.document.borrow().document_id.clone();
        // 带上当前的修订号:内核把它原样带回,文档改过之后回包就被会话门控拒掉
        //(见 bridge::session_state),不会把改之前的图表写到盘上。
        state.webview.post_to_editor(&HostMessage::command_with_request(
            &document_id,
            revision,
            serde_json::json!({ "command": "exportMermaidImage", "text": format.kernel_name() }),
            Some(&request_id),
        ));
        let this_for_timeout = self.clone();
        glib::timeout_add_local_once(crate::documents::mermaid_export::EXPORT_TIMEOUT, move || {
            if let Some((_, done)) = this_for_timeout.mermaid_export_requests.borrow_mut().remove(&request_id) {
                done(this_for_timeout.clone(), Err(crate::documents::mermaid_export::ExportError::TimedOut));
            }
        });
    }

    /// 以只读方式打开:选择文件后以 readOnly=true 载入新标签。
    fn run_open_read_only_dialog(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::new();
        let this = self.clone();
        dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    this.open_document_in_tab_read_only(&path);
                }
            }
        });
    }

    /// 在新窗口中打开:选择文件后创建新窗口并在其中载入。
    fn run_open_in_new_window_dialog(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::new();
        let this = self.clone();
        dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    if let Some(window) = this.create_window() {
                        window.open_document_in_tab(&path);
                    }
                }
            }
        });
    }

    /// 以只读方式打开文档。它已经在某个标签里时切到那个标签:已经只读的什么都不用做,
    /// 还能编辑的先问一声再转(macOS 与 Windows 一致);不在任何标签里才新开一个只读标签。
    fn open_document_in_tab_read_only(self: &Rc<Self>, path: &Path) {
        self.enqueue_open(path, TabOpenRequest::ReadOnly);
    }

    fn confirm_open_read_only(self: &Rc<Self>, state: Rc<TabState>) {
        let current = state.document.borrow().read_only;
        if !needs_confirmation(current) {
            return;
        }
        // 问一声:对话框开着期间用户可能关了标签或换了文档,回包时再核对。
        let document_id = state.document.borrow().document_id.clone();
        let dialog = adw::MessageDialog::builder()
            .heading(self.tr_text("将已打开的文档转为只读？"))
            .body(self.tr_text("当前内容、选区和未保存的修改将保留。"))
            .transient_for(&self.window)
            .modal(true)
            .build();
        dialog.add_response("cancel", &self.tr_text("取消"));
        dialog.add_response("readonly", &self.tr_text("转为只读"));
        dialog.set_response_appearance("readonly", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        let this = self.clone();
        dialog.connect_response(None, move |dialog, response| {
            dialog.close();
            if response == "readonly" && this.tab_still_shows(&state, &document_id) {
                this.apply_read_only(&state, true);
            }
        });
        dialog.present();
    }

    /// 对话框回包时核对:标签还开着,而且还是刚才那个文档(中间没有重新载入或换文档)。
    fn tab_still_shows(&self, state: &Rc<TabState>, document_id: &str) -> bool {
        let open = self.tab_states.borrow().iter().any(|tab| Rc::ptr_eq(tab, state));
        open && state.document.borrow().document_id == document_id
    }

    /// 在工作区定位:侧栏树中选中当前文档(菜单入口)。
    fn reveal_active_tab_in_workspace(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else {
            self.set_status(&self.tr_text("没有打开的文档"));
            return;
        };
        self.reveal_in_workspace(&state);
    }

    /// 在工作区定位 `state` 那个标签的文档(菜单入口对活动标签,标签右键菜单对被右键的标签)。
    fn reveal_in_workspace(self: &Rc<Self>, state: &Rc<TabState>) {
        let path_for_reveal = state.document.borrow().path.clone();
        let Some(path) = path_for_reveal.as_deref() else {
            self.set_status(&self.tr_text("未命名文档无法在工作区定位"));
            return;
        };
        self.sidebar.reveal_workspace_path(path);
    }

    /// 复制当前标签文件路径到剪贴板。
    fn copy_active_tab_path(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        self.copy_tab_path(&state);
    }

    /// 复制 `state` 那个标签的文件路径到剪贴板。
    fn copy_tab_path(self: &Rc<Self>, state: &Rc<TabState>) {
        let Some(path) = state.document.borrow().path.clone() else {
            self.set_status(&self.tr_text("未命名文档没有路径"));
            return;
        };
        self.window
            .clipboard()
            .set_text(&path.to_string_lossy());
        self.set_status(&self.tr_text("路径已复制"));
    }

    /// 在文件管理器中显示(对齐 macOS 的「在 Finder 中显示」;命令 id 沿用它):打开文档所在的
    /// 文件夹。打不开(没有装文件管理器、Flatpak 沙箱里没放行)时在状态栏说明。
    fn reveal_active_tab_in_file_manager(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        self.reveal_in_file_manager(&state);
    }

    fn reveal_in_file_manager(self: &Rc<Self>, state: &Rc<TabState>) {
        let Some(path) = state.document.borrow().path.clone() else {
            self.set_status(&self.tr_text("未命名文档没有路径"));
            return;
        };
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        let this = self.clone();
        launcher.open_containing_folder(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            if let Err(err) = result {
                log::warn!("[reveal] cannot open the containing folder: {}", err.message());
                this.set_status(&this.tr_fmt("无法打开文件管理器：%@", &[&err.message().to_string()]));
            }
        });
    }

    /// 复制当前标签文件内容到剪贴板(请求内核快照,requestId=copy-contents)。
    fn copy_active_file_contents(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        self.copy_tab_contents(&state);
    }

    fn copy_tab_contents(&self, state: &Rc<TabState>) {
        let document_id = state.document.borrow().document_id.clone();
        state
            .webview
            .post_to_editor(&HostMessage::request_snapshot(&document_id, 0, "copy-contents"));
    }

    /// 重命名当前文档(文件菜单入口):输入对话框 + 原地重命名 + 标签同步。
    fn prompt_rename_active_tab(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        let Some(path) = state.document.borrow().path.clone() else {
            self.set_status(&self.tr_text("未命名文档请使用「另存为」"));
            return;
        };
        let this = self.clone();
        let current_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let current_name_for_check = current_name.clone();
        self.prompt_text_input(&self.tr_text("重命名"), &current_name, move |name| {
            if name.is_empty() || name == current_name_for_check {
                return;
            }
            let Some(parent) = path.parent().map(|p| p.to_path_buf()) else {
                return;
            };
            let name = match crate::workspace::mutation::single_segment_name(&name) {
                Ok(name) => name,
                Err(err) => {
                    this.set_status(&this.tr_fmt("重命名失败：%@", &[&err]));
                    return;
                }
            };
            let new_abs = parent.join(&name);
            if new_abs.exists() {
                this.set_status(&this.tr_fmt("同名文件或文件夹已存在。", &[]));
                return;
            }
            match crate::workspace::mutation::rename_without_overwrite(&path, &new_abs) {
                Ok(_) => {
                    this.sync_tabs_after_rename(&path, &new_abs);
                    this.set_status(&this.tr_fmt("已重命名为 %@", &[&name]));
                }
                Err(err) => this.set_status(&this.tr_fmt("重命名失败：%@", &[&err])),
            }
        });
    }

    /// 关闭当前标签页:走 close_page 信号(脏文档触发确认链)。
    fn close_current_tab(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        self.tabs.borrow().close_page(&state.page);
    }

    /// 关闭其他标签页(对齐 macOS closeOtherActiveTabs):活动标签留着,其余的走 close_tabs。
    fn close_other_tabs(self: &Rc<Self>) {
        let Some(active) = self.active_tab() else { return };
        self.close_other_tabs_keeping(&active.page);
    }

    /// 「关闭其他标签」:留下 `keep`,标签条里其余的都关掉。
    fn close_other_tabs_keeping(self: &Rc<Self>, keep: &adw::TabPage) {
        let view = self.tabs.borrow();
        let others: Vec<adw::TabPage> = (0..view.n_pages()).map(|index| view.nth_page(index)).filter(|page| page != keep).collect();
        self.close_tabs(others);
    }

    /// 「关闭右侧标签」(标签右键菜单):标签条里排在 `page` 右边的全部关掉。
    fn close_tabs_to_the_right(self: &Rc<Self>, page: &adw::TabPage) {
        let view = self.tabs.borrow();
        let first = (view.page_position(page) + 1).max(0);
        let on_the_right: Vec<adw::TabPage> = (first..view.n_pages()).map(|index| view.nth_page(index)).collect();
        self.close_tabs(on_the_right);
    }

    /// 关一组标签:一次只关一个——前一个真关掉了才轮到下一个,有未保存修改的会逐个问
    /// 「保存 / 不保存 / 取消」;用户选「取消」这一批就到此为止,后面的留着,已经关掉的不恢复
    /// (对齐 macOS 的 SaveAllPolicy 与 Windows 的 DocumentBatchPolicy)。一次全发出去的话,
    /// 几个未保存的标签会同时叠出几个确认框。
    ///
    /// 新的一批顶掉还在排队的旧批次:上一批走到「保存」后又没有保存成(取消了另存为、
    /// 保存失败)时,队首会一直留在那里。
    fn close_tabs(self: &Rc<Self>, pages: impl IntoIterator<Item = adw::TabPage>) {
        *self.close_queue.borrow_mut() = pages.into_iter().collect();
        self.close_next();
    }

    /// 关队首的标签。它已经被别的途径关掉了就跳过去看下一个。
    fn close_next(self: &Rc<Self>) {
        let Some(page) = self.close_queue.borrow().first().cloned() else { return };
        if self.page_is_open(&page) {
            self.tabs.borrow().close_page(&page);
        } else {
            self.close_queue.borrow_mut().remove(0);
            self.close_next();
        }
    }

    fn page_is_open(&self, page: &adw::TabPage) -> bool {
        let view = self.tabs.borrow();
        (0..view.n_pages()).any(|index| view.nth_page(index) == *page)
    }

    /// 标签页对应的标签状态(那个标签还开着才有)。
    fn tab_state_of(&self, page: &adw::TabPage) -> Option<Rc<TabState>> {
        self.tab_states.borrow().iter().find(|state| state.page == *page).cloned()
    }

    /// 标签的右键菜单(见 ui::tab_menu):右键落在某个标签上就弹出来,命令作用于那个标签,
    /// 活动的标签不动。
    fn install_tab_menu(self: &Rc<Self>) {
        let this = self.clone();
        tab_menu::attach(&self.tab_bar, move |page, rect| this.show_tab_menu(&page, &rect));
    }

    /// 弹出标签 `page` 的右键菜单,指向它在标签条里占的那一块(`rect` 是标签条的本地坐标)。
    fn show_tab_menu(self: &Rc<Self>, page: &adw::TabPage, rect: &gdk::Rectangle) {
        // 右键与弹出之间标签不会被关掉;找不到只是兜底。
        let Some(state) = self.tab_state_of(page) else { return };
        let position = self.tabs.borrow().page_position(page).max(0) as usize;
        let menu_state = self.menu_state_for(&state);
        // 条目旁的快捷键提示与主菜单同源:取此刻的快捷键表(默认表经用户自定义覆盖之后的),
        // GTK 根据当前语言显示修饰键。
        let shortcuts = crate::app::shortcuts(&self.settings.borrow());
        let entries = tab_menu::build(&menu_state, position, &self.lang(), &|command| {
            shortcuts.accel_for(command)
        });
        // 浮层开着的时候又右键了另一个标签:先把上一次的收掉,只留一个。
        if let Some(previous) = self.tab_menu_popover.take() {
            previous.popdown();
        }
        let weak = Rc::downgrade(self);
        let target = state;
        let on_command: Rc<dyn Fn(&str)> = Rc::new(move |command| {
            if let Some(window) = weak.upgrade() {
                window.run_tab_menu_command(&target, command);
            }
        });
        let popover = tab_menu::present(&self.tab_bar, &entries, rect, &self.selection_guard(), on_command);
        *self.tab_menu_popover.borrow_mut() = Some(popover);
    }

    /// 标签右键菜单里点了一项:作用于右键的那个标签。保存直接对那个标签的编辑器发起
    /// (每个标签有自己的编辑器,不必像 macOS、Windows 那样先切过去、保存完再切回)。
    /// 那个标签已经不在了(菜单开着的时候被别的途径关掉)就什么都不做。
    fn run_tab_menu_command(self: &Rc<Self>, state: &Rc<TabState>, command: &str) {
        if self.tab_state_of(&state.page).is_none() {
            return;
        }
        match command {
            "save" => self.save_tab(state),
            "saveAs" => self.run_save_as_dialog(state),
            "closeCurrentTab" => self.close_tabs([state.page.clone()]),
            "closeOtherTabs" => self.close_other_tabs_keeping(&state.page),
            "closeRightTabs" => self.close_tabs_to_the_right(&state.page),
            "restoreClosedTab" => self.reopen_closed_tab(),
            "revealActiveTabInWorkspace" => self.reveal_in_workspace(state),
            "copyActiveTabPath" => self.copy_tab_path(state),
            "revealActiveTabInFinder" => self.reveal_in_file_manager(state),
            _ => {}
        }
    }

    /// 「下一个 / 上一个标签」(Ctrl+Tab / Ctrl+Shift+Tab):到头绕回另一头。
    /// 只有一个标签时不动。按了之后焦点交给新的活动标签的编辑器。
    fn select_neighbor_tab(self: &Rc<Self>, backwards: bool) {
        let count = self.tabs.borrow().n_pages() as usize;
        let current = self.active_tab_index();
        let Some(next) = menu_policy::neighbor_tab(current, count, backwards) else { return };
        self.select_tab(next);
    }

    /// 「切换到标签页 N」(Alt+1–9,取自 Windows):第 N 个标签存在才切过去。
    fn select_tab_at_position(self: &Rc<Self>, position: usize) {
        let count = self.tabs.borrow().n_pages() as usize;
        let Some(index) = menu_policy::tab_at_position(position, count) else { return };
        self.select_tab(index);
    }

    /// 重启编辑器(对齐 macOS restartEditor):重新载入编辑器页面,把当前内容原样放回去。
    /// 页面渲染出错、交互失灵时用它换一个干净的编辑器;未保存的修改、路径、只读、编码、
    /// 文档类型、源码模式都留着,阅读位置回到顶部。
    ///
    /// 分两步:先向内核要一份快照(当前内容与状态),回包到了才重载页面——重载了却拿不到
    /// 内容,未保存的修改就没了。页面重载后握手重走一遍,stylesApplied 到了的时候把快照放回去
    /// (见 send_after_ready)。
    fn restart_editor(self: &Rc<Self>) {
        let Some(state) = self.active_tab() else { return };
        {
            let document = state.document.borrow();
            // 保存正等着内核的快照回包:这时重载页面,那次回包就不会来了,保存悄悄落空。
            if document.pending_save {
                self.set_status(&self.tr_text("编辑器重启失败"));
                return;
            }
            // 已经在等上一次重启的快照了。
            if state.restart_watchdog.borrow().is_some() {
                return;
            }
        }
        let document_id = state.document.borrow().document_id.clone();
        state
            .webview
            .post_to_editor(&HostMessage::request_snapshot(
                &document_id,
                0,
                RESTART_SNAPSHOT_REQUEST,
            ));
        // 页面不响应时回包不会来。等到头就作罢并说明:不动编辑器,内容还在。
        // 标签关掉时这个定时器会被撤掉(connect_page_detached),走不到这里。
        let window = Rc::downgrade(self);
        let state_for_watchdog = state.clone();
        let watchdog = glib::timeout_add_local(std::time::Duration::from_millis(RESTART_SNAPSHOT_TIMEOUT_MS), move || {
            *state_for_watchdog.restart_watchdog.borrow_mut() = None;
            if let Some(window) = window.upgrade() {
                // 与 macOS 拿不到快照时同一句。
                window.set_status(&window.tr_text("编辑器重启失败"));
            }
            glib::ControlFlow::Break
        });
        *state.restart_watchdog.borrow_mut() = Some(watchdog);
    }

    /// 快照回包到了:记下内容与状态,重载页面。之后的事在 send_after_ready 的
    /// stylesApplied 回调里(回放)和 documentLoaded 里(收尾)。
    fn begin_editor_restart(self: &Rc<Self>, state: &Rc<TabState>, snapshot: super::editor_restart::RestartSnapshot) {
        // 回放完成之前不再写恢复快照:页面马上要重载,这时候要的快照没有意义。
        // 回放之后文档还是脏的,dirtyChanged 会重新排一次。
        if let Some(source) = state.recovery_source.borrow_mut().take() {
            source.remove();
        }
        // 回包到了:看门狗撤掉,免得它在重载途中报「重启失败」。
        if let Some(watchdog) = state.restart_watchdog.borrow_mut().take() {
            watchdog.remove();
        }
        // 这句要等回放完成的回报到了再说,否则会被「已加载」盖掉。
        *state.status_after_load.borrow_mut() = Some(self.tr_text("编辑器已重启"));
        state.document.borrow_mut().pending_restart = Some(snapshot);
        // 盖上启动封面:重载到回放完成之间页面是空的,别让一闪而过的空白露出来
        // (documentLoaded 到了再揭开)。
        state.startup_cover.set_visible(true);
        self.send_after_ready(state);
        state.webview.reload_editor_page();
    }

    /// 全屏幕模式(对齐 macOS toggleFullScreen):进出全屏。
    fn toggle_fullscreen(self: &Rc<Self>) {
        if self.window.is_fullscreen() {
            self.window.unfullscreen();
        } else {
            self.window.fullscreen();
        }
    }

    /// 「侧栏设置」:切到工作区或大纲。侧栏收着的时候先展开,不然切了也看不见。
    fn current_outline_width(&self) -> i32 {
        let split = &self.outline_split;
        if self.sidebar.right_outline.is_mapped() && split.position() > 0 {
            (split.width() - split.position()).max(232)
        } else {
            self.outline_width.get()
        }
    }

    fn set_outline_detached(&self, detached: bool) {
        if detached == self.sidebar.outline_detached() {
            return;
        }
        self.outline_width.set(self.current_outline_width());
        self.sidebar.set_outline_detached(detached);
        self.show_right_outline(detached);
    }

    fn show_right_outline(&self, detached: bool) {
        self.sidebar.right_outline.set_visible(detached);
        let split = &self.outline_split;
        if let Some(editor) = split.start_child() {
            editor.set_width_request(if detached { EDITOR_MIN_WIDTH } else { -1 });
        }
        if detached {
            let width = self.outline_width.get();
            // 会话恢复时窗口尚未分配尺寸。等首次布局后再从右边计算分隔条位置。
            split.add_tick_callback(move |split, _| {
                if split.width() <= 0 {
                    return glib::ControlFlow::Continue;
                }
                if split.end_child().is_some_and(|child| child.get_visible()) {
                    let available = (split.width() - EDITOR_MIN_WIDTH).max(232);
                    split.set_position((split.width() - width.clamp(232, available)).max(0));
                }
                glib::ControlFlow::Break
            });
        }
    }

    fn show_sidebar_page(self: &Rc<Self>, page: super::sidebar::SidebarPage) {
        self.queue_application_menu(false);
        if self.paned.position() == 0 {
            self.animate_sidebar_toggle();
        }
        self.sidebar.show_page(page);
    }

    fn reopen_closed_tab(self: &Rc<Self>) {
        self.queue_open(PendingOpen::Reopen);
    }

    fn closed_viewport(record: &crate::data::session::ClosedTab) -> super::session_viewport::RestoreTab {
        super::session_viewport::RestoreTab {
            recovery_id: None,
            untitled_sequence: record.untitled_sequence,
            detached_plain_text: record.save_format.as_ref().is_some_and(|format| format.plain_text),
            save_format: record.save_format.clone(),
            source_mode: record.source_mode,
            viewport: super::session_viewport::Viewport {
                scroll_top: record.scroll_top,
                reading_anchor: record.reading_anchor.clone(),
                visual_selection: record.visual_selection,
                source_selection: record.source_selection,
            },
        }
    }

    async fn reopen_draft(self: &Rc<Self>, record: crate::data::session::ClosedTab) {
        let original = (!self.settings.borrow().multi_tab_enabled).then(|| self.active_tab()).flatten();
        let position = if let Some(state) = original {
            let Some(index) = self.close_for_replacement(&state).await else { return };
            Some(index)
        } else {
            None
        };
        if !self.can_accept_tabs() { return; }
        let page = self.create_tab_inner(
            None, DocumentSnapshot::default(), record.draft.as_deref().map(str::to_owned),
            "markdown", record.read_only, Some(Self::closed_viewport(&record)),
        );
        self.consume_closed_tab(&record);
        self.restore_tab_position(&page, position);
        self.tabs.borrow().set_selected_page(&page);
    }

    fn consume_closed_tab(&self, record: &crate::data::session::ClosedTab) {
        // 单文档替换可能刚把另一个标签放到栈顶，不能直接 pop。
        let mut history = self.closed_tabs.borrow_mut();
        if let Some(index) = history.iter().rposition(|entry| entry == record) {
            history.remove(index);
        }
    }

    /// 状态栏开关(只影响当前窗口)。
    fn toggle_status_bar(self: &Rc<Self>) {
        let visible = !self.status_bar.is_visible();
        self.status_bar.set_visible(visible);
        self.set_status(&self.tr_text(if visible { "已显示状态栏" } else { "已隐藏状态栏" }));
    }

    /// 「展开菜单栏」:主菜单在汉堡按钮与菜单栏两种形态之间切换(见 apply_menu_bar_form)。
    /// 状态栏开关只管当前窗口;这一个跨启动记住(立刻存盘),开着好几个窗口时每个窗口都跟着换。
    fn toggle_menu_bar(self: &Rc<Self>) {
        let shown = !self.settings.borrow().menu_bar_visible;
        self.settings.borrow_mut().menu_bar_visible = shown;
        // 设置是所有窗口共用的那一份:每个窗口都跟着换形态,「展开菜单栏」的勾选才对得上。
        for window in self.windows.borrow().iter() {
            window.apply_menu_bar_form();
            window.refresh_menu_actions();
            window.set_status(&window.tr_text(if shown { "已显示菜单栏" } else { "已隐藏菜单栏" }));
        }
        crate::app::persist_settings(&self.settings.borrow());
    }

    /// 最简模式(对齐 macOS toggleFocusMode):隐藏侧栏与状态栏,退出时恢复进入前的状态。
    fn toggle_minimal_mode(self: &Rc<Self>) {
        self.queue_application_menu(false);
        if self.minimal_mode.get() {
            let (sidebar, status) = self.minimal_restore.get();
            self.minimal_mode.set(false);
            if self.sidebar.outline_detached() {
                self.show_right_outline(true);
            }
            if sidebar && self.paned.position() == 0 {
                self.animate_sidebar_toggle();
            }
            self.status_bar.set_visible(status);
            self.set_status(&self.tr_text("最简模式已关闭"));
            return;
        }
        self.minimal_restore.set((self.paned.position() > 0, self.status_bar.is_visible()));
        self.minimal_mode.set(true);
        if self.sidebar.outline_detached() {
            self.outline_width.set(self.current_outline_width());
            self.show_right_outline(false);
        }
        if self.paned.position() > 0 {
            self.animate_sidebar_toggle();
        }
        self.status_bar.set_visible(false);
        self.set_status(&self.tr_text("最简模式已开启"));
    }

    /// 关闭工作区(文件菜单入口):清侧栏/监视器与根记录。
    fn close_workspace(self: &Rc<Self>) {
        self.queue_application_menu(true);
        self.sidebar.set_workspace_root(None);
        *self.workspace_root.borrow_mut() = None;
        *self.watcher.borrow_mut() = None;
        self.set_status(&self.tr_text("已关闭工作区"));
    }

    fn send_command_to_active(self: &Rc<Self>, command: &str) {
        if let Some(state) = self.active_tab() {
            let document_id = state.document.borrow().document_id.clone();
            state.webview.post_to_editor(&HostMessage::command_with_request(
                &document_id,
                0,
                serde_json::json!({ "command": command }),
                None,
            ));
        }
    }

    /// 带 text 参数的内核命令(如 setLink 的地址、setEditorFocusMode 的 1/0)。
    fn send_command_to_active_with_text(self: &Rc<Self>, command: &str, text: &str) {
        if let Some(state) = self.active_tab() {
            let document_id = state.document.borrow().document_id.clone();
            state.webview.post_to_editor(&HostMessage::command_with_request(
                &document_id,
                0,
                serde_json::json!({ "command": command, "text": text }),
                None,
            ));
        }
    }

    /// 发一条无参的内核命令,并在状态栏报一声结果(`status` 是已经按界面语言翻好的)。
    fn send_command_to_active_with_status(self: &Rc<Self>, command: &str, status: &str) {
        self.send_command_to_active(command);
        self.set_status(status);
    }

    /// 命令入口:路由(透传 vs 宿主)后分发。只读文档先拦:改文档的命令到不了内核,
    /// 需要宿主先做事的命令(弹对话框、拷图片)也不会白做一遍。
    fn dispatch_command(self: &Rc<Self>, command_id: &str) {
        let route = route(command_id);
        let id = match route {
            CommandRoute::Passthrough => command_id,
            CommandRoute::Host(id) => id,
        };
        let read_only = self.active_tab().is_some_and(|state| state.document.borrow().read_only.read_only);
        if read_only && is_blocked(true, id) {
            return;
        }
        match route {
            CommandRoute::Passthrough => self.send_command_to_active(command_id),
            CommandRoute::Host(id) => self.dispatch_host_command(id),
        }
    }

    fn dispatch_host_command(self: &Rc<Self>, id: &str) {
        self.queue_application_menu(false);
        match id {
            "open" => self.run_open_dialog(),
            "openReadOnly" => self.run_open_read_only_dialog(),
            "openInNewWindow" => self.run_open_in_new_window_dialog(),
            "revealActiveTabInWorkspace" => self.reveal_active_tab_in_workspace(),
            "copyActiveTabPath" => self.copy_active_tab_path(),
            "copyActiveFileContents" => self.copy_active_file_contents(),
            "renameActiveTab" => self.prompt_rename_active_tab(),
            "closeCurrentTab" => self.close_current_tab(),
            "closeOtherTabs" => self.close_other_tabs(),
            "closeRightTabs" => {
                // 作为命令发给活动标签(标签右键菜单走 run_tab_menu_command,针对被右键的标签)。
                if let Some(state) = self.active_tab() {
                    self.close_tabs_to_the_right(&state.page);
                }
            }
            "revealActiveTabInFinder" => self.reveal_active_tab_in_file_manager(),
            "toggleFullScreen" => self.toggle_fullscreen(),
            "restartEditor" => self.restart_editor(),
            mode @ ("treeView" | "listView") => {
                self.sidebar.set_list_mode(mode == "listView");
                self.show_sidebar_page(super::sidebar::SidebarPage::Workspace);
            }
            "workspaceTab" => self.show_sidebar_page(super::sidebar::SidebarPage::Workspace),
            "toggleDetachedOutline" => {
                if self.minimal_mode.get() {
                    self.toggle_minimal_mode();
                }
                self.set_outline_detached(!self.sidebar.outline_detached());
            }
            "outlineTab" => {
                if self.minimal_mode.get() {
                    self.toggle_minimal_mode();
                }
                if self.sidebar.outline_detached() {
                    self.sidebar.focus_outline();
                } else {
                    self.show_sidebar_page(super::sidebar::SidebarPage::Outline);
                }
            }
            "setZoom50" => self.set_active_tab_zoom(50),
            "setZoom75" => self.set_active_tab_zoom(75),
            "setZoom90" => self.set_active_tab_zoom(90),
            "setZoom100" => self.set_active_tab_zoom(100),
            "setZoom110" => self.set_active_tab_zoom(110),
            "setZoom125" => self.set_active_tab_zoom(125),
            "setZoom150" => self.set_active_tab_zoom(150),
            "setZoom175" => self.set_active_tab_zoom(175),
            "setZoom200" => self.set_active_tab_zoom(200),
            "tabNext" => self.select_neighbor_tab(false),
            "tabPrevious" => self.select_neighbor_tab(true),
            "closeFolder" => self.close_workspace(),
            "save" => self.save_active_tab(),
            "saveAll" => self.save_all_tabs(),
            "saveAs" => self.save_active_tab_as(),
            "toggleSidebar" => self.animate_sidebar_toggle(),
            "recoverUnsavedFiles" => crate::app::show_recovery_dialog(self),
            "export" => export_dialog::show(self),
            "exportWithLastSettings" => export_dialog::export_with_last_settings(self),
            "print" => export_dialog::print_active(self),
            "toggleReadOnlyMode" => self.toggle_read_only_mode(),
            "showAbout" => self.show_about_dialog(),
            "openWelcome" => {
                self.open_help_document(crate::data::help_documents::HelpDocument::Welcome, true);
            }
            "openChangelog" => {
                self.open_help_document(crate::data::help_documents::HelpDocument::Changelog, false);
            }
            "checkForUpdates" => super::updates::check(self, true),
            "codeFormatterManager" => super::code_formatters::show(self),
            "installOptionalFonts" => super::optional_fonts::show(self, self.gtk_window(), || {}),
            "learnMarkdown" => open_uri("https://markdown.com.cn/basic-syntax/index.html"),
            "openHelp" => open_uri("https://github.com/zhuanshunjishi2017/markleaf/blob/main/README.md"),
            "openLink" => {
                // 右键菜单"打开链接":链接地址取自最近 commandState 缓存。
                let href = self
                    .active_tab()
                    .and_then(|state| state.command_state.borrow().link_href().map(str::to_string));
                if let Some(href) = href {
                    self.open_link(&href);
                }
            }
            "sourceMode" => self.send_command_to_active("toggleSourceMode"),
            "find" => self.show_find_bar(false),
            "replace" => self.show_find_bar(true),
            "showPreferences" => self.show_preferences_dialog(),
            "showShortcuts" => crate::ui::shortcuts_window::show(self.clone()),
            "showStatusBarSettings" => self.show_status_bar_settings_dialog(),
            "newWindow" => { self.create_window(); }
            "new" => {
                self.create_tab_blank();
            }
            // 新建文本文件:与 Markdown 新标签同一入口,只是文档类型不同。
            "newPlainText" => self.create_tab_blank_with_type("plainText"),
            // 缩放:沿用状态栏的缩放入口(百分比,100 为基准)。
            "zoomIn" => self.zoom_active_by(10),
            "zoomOut" => self.zoom_active_by(-10),
            "resetZoom" => self.set_active_tab_zoom(100),
            // 打开文件夹:复用专用 action 的文件夹对话框。
            "openFolder" => self.run_open_folder_dialog(),
            // 超链接、脚注、表格尺寸、代码语言、标题、公式编号:先在对话框里拿到参数再发给内核。
            "insertLink" => self.prompt_link(None),
            "editLink" => self.prompt_link(self.command_state().and_then(|context| context.link_href().map(str::to_string))),
            "insertFootnote" => self.prompt_insert_footnote(),
            "insertTable" => self.prompt_table_size(),
            // 段落专注模式 / 打字机模式:开关状态由宿主记住,翻转发给内核。
            "toggleEditorFocusMode" => {
                let next = !self.focus_mode.get();
                self.focus_mode.set(next);
                self.send_command_to_active_with_text("setEditorFocusMode", if next { "1" } else { "0" });
                self.set_status(&self.tr_text(if next { "段落专注模式已开启" } else { "段落专注模式已关闭" }));
            }
            "toggleTypewriterMode" => {
                let next = !self.typewriter_mode.get();
                self.typewriter_mode.set(next);
                self.send_command_to_active_with_text("setEditorTypewriterMode", if next { "1" } else { "0" });
                self.set_status(&self.tr_text(if next { "打字机模式已开启" } else { "打字机模式已关闭" }));
            }
            "toggleStatusBar" => self.toggle_status_bar(),
            "toggleMenuBar" => self.toggle_menu_bar(),
            "toggleFocusMode" => self.toggle_minimal_mode(),
            "restoreClosedTab" => self.reopen_closed_tab(),
            // 切换到标签页 N(Alt+N,取自 Windows):序号从 1 起,第 N 个标签存在才切过去。
            "switchToTab1" => self.select_tab_at_position(1),
            "switchToTab2" => self.select_tab_at_position(2),
            "switchToTab3" => self.select_tab_at_position(3),
            "switchToTab4" => self.select_tab_at_position(4),
            "switchToTab5" => self.select_tab_at_position(5),
            "switchToTab6" => self.select_tab_at_position(6),
            "switchToTab7" => self.select_tab_at_position(7),
            "switchToTab8" => self.select_tab_at_position(8),
            "switchToTab9" => self.select_tab_at_position(9),
            "showThemeSettings" => self.show_style_settings_dialog(),
            "declareCodeLanguage" => self.prompt_code_language(),
            "editTableCaption" => self.prompt_caption("setTableCaption", self.tr_text("编辑表格标题")),
            "editImageCaption" => self.prompt_caption("setImageCaption", self.tr_text("编辑图片标题")),
            "setMathNumber" => self.prompt_math_number(),
            "resetFootnoteLabel" => self.prompt_reset_footnote_label(),
            // 公式与 Mermaid 的源码编辑、重新渲染、删除:内核自带实现,直接交给它。
            "editMath" | "editMermaid" | "rerenderMermaid" | "deleteMermaid" => self.send_command_to_active(id),
            // 脚注:转到引用要等内核回包(找不到时提示);删除类顺带报一声状态栏。
            "goToFootnoteReference" => self.go_to_footnote_reference(),
            "goToFootnoteDefinition" | "deleteFootnoteReference" => self.send_command_to_active(id),
            "clearFootnoteReferences" => self.send_command_to_active_with_status(id, &self.tr_text("已清空引用")),
            "deleteFootnote" => self.send_command_to_active_with_status(id, &self.tr_text("已删除脚注")),
            // 复制整段代码:文本取自内核报来的命令状态(代码块与 Front Matter 的右键菜单)。
            "copyCodeBlock" => {
                let text = self.command_state().and_then(|context| context.code_block_text().map(str::to_string));
                match text {
                    Some(text) => self.copy_code_block_text(&text),
                    None => self.set_status(&self.tr_text("无法复制整段代码")),
                }
            }
            // 图片:本地图片拷入 assets 或引用原位置;网络图片只写引用;另存为读原始数据。
            "insertImage" => self.pick_local_image(false),
            "changeImage" => self.pick_local_image(true),
            "insertImageFromUrl" => self.prompt_image_url(),
            "saveImageAs" => self.save_image_as(),
            // 图表:先问格式再开保存框,由内核把选中的图表渲染出来(对齐两端 saveMermaidAs)。
            "saveMermaidAs" => self.save_mermaid_as(),
            // macOS 将菜单 id rotateImage 映射为内核 rotateImageClockwise(M1 审计顺延项)。
            "rotateImage" => self.send_command_to_active("rotateImageClockwise"),
            // 调整图片大小:菜单 id 带着百分比,内核收的是 resizeImage 加文本参数(与 macOS 相同)。
            "resizeImage50" => self.send_command_to_active_with_text("resizeImage", "50"),
            "resizeImage75" => self.send_command_to_active_with_text("resizeImage", "75"),
            "resizeImage90" => self.send_command_to_active_with_text("resizeImage", "90"),
            "resizeImage100" => self.send_command_to_active_with_text("resizeImage", "100"),
            "undo" | "redo" | "toggleBold" | "toggleItalic" | "toggleUnderline" | "toggleStrike"
            | "toggleHighlight" | "toggleBlockquote" | "promoteHeading" | "demoteHeading"
            | "selectAll" | "exitCode" | "insertHorizontalRule"
            | "insertLineBefore" | "insertLineAfter" | "clearFormat" | "setParagraph" => {
                self.send_command_to_active(id)
            }
            // 剪贴板:请内核导出选区 / 把剪贴板内容交给内核(与两端同一套流程)。
            "cut" => self.copy_selection_as(CopyMode::Formatted, true),
            "copy" => self.copy_selection_as(CopyMode::Formatted, false),
            "copyMarkdown" => self.copy_selection_as(CopyMode::Markdown, false),
            "copyPlain" => self.copy_selection_as(CopyMode::PlainText, false),
            "copyHtml" => self.copy_selection_as(CopyMode::Html, false),
            "copyLinkAddress" => self.copy_link_address(),
            "paste" => self.paste_into_active(false),
            "pastePlainText" => self.paste_into_active(true),
            // 插入类命令内核自带无参实现:透传。
            "toggleCodeBlock" | "insertMathInline" | "insertMathBlock" | "insertMermaid"
            | "showFrontMatter" | "rerenderAllMermaid" | "formatPainter"
            | "formatCodeBlock" | "duplicateParagraph" | "deleteParagraph" => {
                self.send_command_to_active(id)
            }
            // Linux 首发未映射的宿主命令:显式提示,不静默。
            other => {
                if let Some(sample) = crate::data::help_documents::sample(other) {
                    self.open_help_document(crate::data::help_documents::HelpDocument::Sample(sample), false);
                    return;
                }
                log::warn!("[command] 宿主命令 {other} 尚未映射");
                self.set_status(&self.tr_fmt("此功能在 Linux 版尚未支持：%@", &[&other]));
            }
        }
    }

    /// 新窗口:复用本窗口的 app/context/settings,注册进窗口表。
    fn create_window(self: &Rc<Self>) -> Option<Rc<Self>> {
        let app = self.window.application()?.downcast::<adw::Application>().ok()?;
        let window = AppWindow::new(&app, &self.context, self.settings.clone(), self.windows.clone());
        if let Some(archive) = self.session_archive.borrow().clone() {
            window.set_session_archive(archive);
        }
        window.present();
        self.windows.borrow_mut().push(window.clone());
        Some(window)
    }

    /// 空白新标签(未命名文档)。
    pub(crate) fn create_tab_blank(self: &Rc<Self>) {
        self.create_tab_blank_with_type("markdown");
    }

    /// 五页偏好设置窗口(文件 / 编辑器 / 外观 / 通用 / 图片)。
    fn show_preferences_dialog(self: &Rc<Self>) {
        self.set_preferences_page(0);
        self.show_preferences(0);
    }

    /// 「自定义状态栏」对话框:10 项显示开关 + 命令状态显示模式(对齐桌面)。
    /// 确定写回 settings.status_bar 并立即刷新可见性;取消不保存。
    #[allow(deprecated)]
    pub fn show_status_bar_settings_dialog(self: &Rc<Self>) {
        let dialog = gtk::Dialog::builder()
            .title(self.tr_text("自定义状态栏"))
            .transient_for(&self.window)
            .modal(true)
            .default_width(460)
            .build();
        dialog.add_button(&self.tr_text("取消"), gtk::ResponseType::Cancel);
        dialog.add_button(&self.tr_text("确定"), gtk::ResponseType::Apply);

        let grid = gtk::Grid::new();
        grid.set_row_spacing(10);
        grid.set_column_spacing(28);
        grid.set_margin_top(12);
        grid.set_margin_bottom(12);
        grid.set_margin_start(16);
        grid.set_margin_end(16);

        let current = self.settings.borrow().status_bar.clone();
        let make_check = |label: &str, on: bool| {
            let check = gtk::CheckButton::with_label(&self.tr_text(label));
            check.set_active(on);
            check
        };
        let sidebar_toggle_check = make_check("显示侧栏切换按钮", current.sidebar_toggle_visible);
        let command_status_check = make_check("显示命令状态", current.command_status_visible);
        let word_count_check = make_check("显示字符数", current.word_count_visible);
        let block_type_check = make_check("显示块类型", current.block_type_visible);
        let position_check = make_check("显示光标位置", current.position_visible);
        let encoding_check = make_check("显示编码", current.encoding_visible);
        let new_line_check = make_check("显示换行符", current.new_line_visible);
        let mode_toggle_check = make_check("显示源码/可视化切换", current.mode_toggle_visible);
        let zoom_check = make_check("显示缩放比例", current.zoom_visible);

        let command_mode_combo = gtk::ComboBoxText::new();
        for title in ["始终显示", "临时显示", "隐藏"] {
            command_mode_combo.append_text(&self.tr_text(title));
        }
        let mode_index = match current.command_display_mode {
            StatusBarCommandDisplayMode::Always => 0,
            StatusBarCommandDisplayMode::Temporary => 1,
            StatusBarCommandDisplayMode::Hidden => 2,
        };
        command_mode_combo.set_active(Some(mode_index));
        let command_mode_row = gtk::Label::builder()
            .label(self.tr_text("命令状态显示方式"))
            .halign(gtk::Align::Start)
            .build();

        let cells: [(&gtk::CheckButton, i32, i32); 9] = [
            (&sidebar_toggle_check, 0, 0),
            (&word_count_check, 1, 0),
            (&command_status_check, 0, 1),
            (&block_type_check, 1, 1),
            (&position_check, 0, 2),
            (&encoding_check, 1, 2),
            (&new_line_check, 0, 3),
            (&mode_toggle_check, 1, 3),
            (&zoom_check, 0, 4),
        ];
        for (check, column, row) in cells {
            check.set_halign(gtk::Align::Start);
            grid.attach(check, column, row, 1, 1);
        }
        grid.attach(&command_mode_row, 0, 5, 1, 1);
        grid.attach(&command_mode_combo, 1, 5, 1, 1);

        dialog.content_area().append(&grid);

        let _this = self.clone();
        let this = self.clone();
        dialog.connect_response(move |dialog, response| {
            if response != gtk::ResponseType::Apply {
                dialog.close();
                return;
            }
            let mode = match command_mode_combo.active() {
                Some(1) => StatusBarCommandDisplayMode::Temporary,
                Some(2) => StatusBarCommandDisplayMode::Hidden,
                _ => StatusBarCommandDisplayMode::Always,
            };
            {
                let mut settings = this.settings.borrow_mut();
                settings.status_bar = crate::data::settings::StatusBarSettings {
                    sidebar_toggle_visible: sidebar_toggle_check.is_active(),
                    command_status_visible: command_status_check.is_active(),
                    command_display_mode: mode,
                    word_count_visible: word_count_check.is_active(),
                    block_type_visible: block_type_check.is_active(),
                    position_visible: position_check.is_active(),
                    encoding_visible: encoding_check.is_active(),
                    new_line_visible: new_line_check.is_active(),
                    mode_toggle_visible: mode_toggle_check.is_active(),
                    zoom_visible: zoom_check.is_active(),
                };
                crate::app::persist_settings(&settings);
            }
            this.refresh_status_bar_visibility();
            this.set_status(&this.tr_text("已保存"));
            dialog.close();
        });
        dialog.present();
    }

    fn apply_shell_theme(&self) {
        let catalog = crate::export::styles::global();
        super::shell_theme::apply(self.current_theme_id().as_deref().and_then(|id| catalog.theme(id)));
    }

    fn follow_dark_mode(self: &Rc<Self>) {
        self.apply_shell_theme();
        let style = adw::StyleManager::default();
        let this = Rc::downgrade(self);
        style.connect_dark_notify(move |_style| {
            let Some(this) = this.upgrade() else { return };
            // 深浅切换:重新下发样式(跟随系统时配色主题随外观变化)。
            this.reapply_styles();
        });
    }

    /// 主题设置(对齐 macOS 的主题设置窗口):颜色主题与排版样式两页,点选即生效。
    pub fn show_style_settings_dialog(self: &Rc<Self>) {
        crate::ui::theme_settings::show(self.clone());
    }

    /// 下发给内核的 applyStyles 载荷:整个样式目录 + 当前排版样式与配色主题。
    fn apply_styles_payload(self: &Rc<Self>) -> serde_json::Value {
        let catalog = crate::export::styles::global();
        let theme_id = self.current_theme_id();
        let theme_css = theme_id
            .as_deref()
            .and_then(|id| catalog.theme(id))
            .map(|theme| theme.css.as_str())
            .unwrap_or("");
        let active_style = self.settings.borrow().markdown_style.clone();
        let mut payload = catalog.apply_styles_payload(&active_style, theme_css, false);
        super::editor_settings::apply_host_style_overrides(&mut payload);
        if let Some(serde_json::Value::String(css)) = payload.get_mut("baseCss") {
            css.push_str(&crate::fonts::css());
        }
        payload
    }

    pub(crate) fn refresh_optional_fonts(&self) {
        for window in self.windows.borrow().iter() {
            window.reapply_styles();
        }
    }

    /// 把当前样式目录与主题重新下发给所有标签(深浅切换时)。
    fn reapply_styles(self: &Rc<Self>) {
        self.apply_shell_theme();
        let payload = self.apply_styles_payload();
        for state in self.tab_states.borrow().iter() {
            let document_id = state.document.borrow().document_id.clone();
            state.webview.post_to_editor(&HostMessage::apply_styles(&document_id, payload.clone()));
        }
    }

    /// 给已 ready 的标签下发设置。首次载入时返回待文档载入后发送的高亮值。
    fn send_editor_settings(self: &Rc<Self>, state: &Rc<TabState>, defer_highlight: bool) -> Option<String> {
        let (script, commands) = {
            let settings = self.settings.borrow();
            let payload = super::editor_settings::visual_variables(&settings);
            let lang = crate::l10n::resolve_language(&settings.display_language);
            (
                super::editor_settings::apply_visual_variables_script(&payload),
                super::editor_settings::editor_commands(&settings, &lang),
            )
        };
        state.webview.run_script(&script);
        let languages = crate::data::code_formatters::available_languages(&self.settings.borrow().code_formatter_paths);
        self.send_formatter_settings(state, &languages);
        let mut highlight = None;
        for (command, text) in commands {
            if defer_highlight && command == "setCodeHighlightVisible" {
                highlight = Some(text);
            } else {
                self.send_command(state, command, &text);
            }
        }
        highlight
    }

    /// 设置变更后对所有已 ready 的标签重发(偏好设置与未来的设置窗口共用)。
    /// 还没 ready 的标签会在 stylesApplied 的回调里拿到最新设置,不会漏。
    pub fn apply_editor_settings(self: &Rc<Self>) {
        for state in self.tab_states.borrow().iter() {
            if !state.session.borrow().document_id().is_empty() {
                self.send_editor_settings(state, false);
            }
        }
    }

    fn send_formatter_settings(&self, state: &TabState, languages: &[&str]) {
        let document_id = state.document.borrow().document_id.clone();
        state.webview.post_to_editor(&HostMessage::code_formatter_settings(&document_id, languages));
    }

    pub(super) fn refresh_code_formatters(&self) {
        let languages = crate::data::code_formatters::available_languages(&self.settings.borrow().code_formatter_paths);
        for window in self.windows.borrow().iter() {
            for state in window.tab_states.borrow().iter() {
                if !state.session.borrow().document_id().is_empty() {
                    window.send_formatter_settings(state, &languages);
                }
            }
        }
    }

    fn format_code_block(self: &Rc<Self>, state: &Rc<TabState>, message: EditorMessage) {
        use crate::data::code_formatters as service;
        let Some(request_id) = message.request_id.filter(|id| !id.is_empty() && id.len() <= 128) else { return };
        let document_id = message.document_id;
        let revision = message.revision;
        let document = state.document.borrow();
        if document_id != document.document_id {
            return;
        }
        let read_only = document.read_only.read_only;
        drop(document);
        let request = message.payload.and_then(|payload| serde_json::from_value::<service::Request>(payload).ok());
        let failure = if read_only {
            Some(self.tr_text("只读模式"))
        } else if request.is_none() {
            Some(self.tr_text("格式化请求无效。"))
        } else if state.formatting.get() {
            Some(self.tr_text("正在格式化代码…"))
        } else {
            None
        };
        if let Some(failure) = failure {
            state.webview.post_to_editor(&HostMessage::code_format_result(&document_id, revision, &request_id,
                serde_json::json!({ "status": "failed", "message": failure })));
            return;
        }
        let Some(request) = request else { return };
        state.formatting.set(true);
        if self.active_tab().is_some_and(|tab| Rc::ptr_eq(&tab, state)) {
            self.set_status(&self.tr_text("正在格式化代码…"));
        }
        let (paths, dialect) = {
            let settings = self.settings.borrow();
            (settings.code_formatter_paths.clone(), settings.sql_formatter_dialect.clone())
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(14_500);
        let owner = Rc::downgrade(self);
        let state = Rc::downgrade(state);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || service::format(request, &paths, &dialect, deadline)).await;
            let (Some(owner), Some(state)) = (owner.upgrade(), state.upgrade()) else { return };
            state.formatting.set(false);
            if !owner.tab_states.borrow().iter().any(|tab| Rc::ptr_eq(tab, &state))
                || state.document.borrow().document_id != document_id
            {
                return;
            }
            let stale = state.session.borrow().confirmed_revision() != revision || state.document.borrow().read_only.read_only;
            let (status, payload) = super::code_formatters::result_payload(&owner, result.ok(), stale);
            state.webview.post_to_editor(&HostMessage::code_format_result(&document_id, revision, &request_id, payload));
            if owner.active_tab().is_some_and(|tab| Rc::ptr_eq(&tab, &state)) {
                owner.set_status(&status);
            }
        });
    }

    /// 供偏好设置保存新文档编码/换行默认值。
    pub fn new_document_defaults(&self) -> (EncodingDecision, crate::documents::encoding::NewLinePolicy) {
        let settings = self.settings.borrow();
        let encoding = ENCODING_CHOICES
            .iter()
            .copied()
            .find(|choice| choice.eq_ignore_ascii_case(&settings.default_encoding))
            .and_then(EncodingDecision::from_menu_choice)
            .unwrap_or_else(EncodingDecision::utf8);
        let newline = if settings.new_line_style == "crlf" {
            crate::documents::encoding::NewLinePolicy::Crlf
        } else {
            crate::documents::encoding::NewLinePolicy::Lf
        };
        (encoding, newline)
    }
}

// ---- EditorWebView 的 ready 通知通道 ----
// ready 前缓存时序:connect_ready 由窗口在装载页面前注册。

fn open_uri(uri: &str) {
    let _ = gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::mermaid_export::{DiagramFormat, ExportError};

    #[test]
    fn status_bar_localizes_all_heading_levels() {
        for (language, name) in [
            ("zh-Hans", "标题"),
            ("zh-Hant", "標題"),
            ("en-US", "Heading"),
            ("ja-JP", "見出し"),
        ] {
            for level in 1..=6 {
                assert_eq!(
                    block_type_display_name(language, &format!("heading{level}")),
                    format!("{name} {level}"),
                );
            }
        }
    }

    #[test]
    fn diagram_format_buttons_show_the_format_names() {
        // 格式名不翻译:按钮上的字不随界面语言变。PNG 标出是 2 倍尺寸(与两端同一写法)。
        assert_eq!(mermaid_format_label(DiagramFormat::Png), "PNG (2×)");
        assert_eq!(mermaid_format_label(DiagramFormat::Svg), "SVG");
    }

    #[test]
    fn a_format_dialog_response_names_a_format_or_cancels() {
        // 响应 id 就是格式的内核名。
        assert_eq!(mermaid_format_of_response("png"), Some(DiagramFormat::Png));
        assert_eq!(mermaid_format_of_response("svg"), Some(DiagramFormat::Svg));
        // 「取消」、关掉对话框、按 Esc 都不是格式;不是内核名的响应、大小写不一的也不是。
        for not_a_format in ["cancel", "", "PNG", "pdf", "png "] {
            assert_eq!(mermaid_format_of_response(not_a_format), None, "{not_a_format:?}");
        }
    }

    #[test]
    fn a_kernel_error_is_reported_verbatim_in_the_interface_language() {
        // 内核自己报的错原样跟在「失败」后面(消息是内核的英文,两端也这样显示)。
        let error = ExportError::Reported("Diagram has not rendered successfully".into());
        assert_eq!(mermaid_export_failure_text("zh-Hans", &error), "图片另存为失败：Diagram has not rendered successfully");
        assert_eq!(mermaid_export_failure_text("en-US", &error), "Failed to save image: Diagram has not rendered successfully");
        assert_eq!(mermaid_export_failure_text("zh-Hant", &error), "圖片另存為失敗：Diagram has not rendered successfully");
        assert_eq!(mermaid_export_failure_text("ja-JP", &error), "画像の保存に失敗しました：Diagram has not rendered successfully");
    }

    #[test]
    fn a_timeout_has_its_own_message() {
        assert_eq!(mermaid_export_failure_text("zh-Hans", &ExportError::TimedOut), "图像导出超时");
        assert_eq!(mermaid_export_failure_text("en-US", &ExportError::TimedOut), "Image export timed out");
    }

    #[test]
    fn a_broken_or_oversized_reply_is_reported_the_same_way() {
        // 回包坏了、超过大小上限:同一句,说不出更具体的原因。
        for error in [ExportError::Malformed, ExportError::TooLarge] {
            assert_eq!(mermaid_export_failure_text("zh-Hans", &error), "图片另存为失败：导出的图片数据无效。", "{error:?}");
            assert_eq!(mermaid_export_failure_text("zh-Hant", &error), "圖片另存為失敗：匯出的圖片資料無效。", "{error:?}");
            assert_eq!(mermaid_export_failure_text("en-US", &error), "Failed to save image: The exported image data is invalid.", "{error:?}");
            assert_eq!(mermaid_export_failure_text("ja-JP", &error), "画像の保存に失敗しました：書き出した画像データが無効です。", "{error:?}");
        }
    }
}
