// 「恢复未保存的文件」对话框(对齐 macOS RecoveryWindowController 与 Windows
// RecoveryDialog):列出待恢复快照,逐条打开、保存、另存为…、丢弃,或全部丢弃。
// 一条处理完自动选中相邻行,全部处理完即关闭。
use std::cell::RefCell;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;

use crate::data::recovery::{RecoveryEntry, discard_recovery};
use crate::documents::store::{read_document, write_document};
use crate::ui::window::AppWindow;

/// 待恢复快照按保存时间倒序(最新的在前,对齐 macOS pendingRecoveries)。
pub fn newest_first(mut entries: Vec<RecoveryEntry>) -> Vec<RecoveryEntry> {
    entries.sort_by(|a, b| {
        b.saved_at
            .cmp(&a.saved_at)
            .then_with(|| a.document_id.cmp(&b.document_id))
    });
    entries
}

/// 移除 `removed` 行后下一选中行;无剩余返回 None
/// (对齐 macOS RecoveryQueueSelection.nextRow)。
pub fn next_row_after_removing(removed: usize, remaining: usize) -> Option<usize> {
    (remaining > 0).then(|| removed.min(remaining - 1))
}

/// 「名称」列:快照显示名 → 原路径文件名 → 「未命名文档」兜底
/// (旧快照没有 displayName,退回原路径的文件名)。
pub fn display_name_of(entry: &RecoveryEntry, untitled: &str) -> String {
    if let Some(name) = entry.display_name.as_deref().filter(|name| !name.is_empty()) {
        return name.to_string();
    }
    file_name_of(entry.path.as_deref()).unwrap_or_else(|| untitled.to_string())
}

/// 「原路径」列:原路径;从未保存过的文档显示「（未保存）」。
pub fn original_path_of(entry: &RecoveryEntry, unsaved: &str) -> String {
    entry.path.clone().unwrap_or_else(|| unsaved.to_string())
}

/// 另存为的默认文件名:有原路径取其文件名;否则以显示名(缺省为「恢复的文档」)
/// 加 .md(对齐 macOS RecoveryWindowController.saveAs)。
pub fn save_as_base_name(entry: &RecoveryEntry, recovered_stem: &str) -> String {
    if let Some(name) = file_name_of(entry.path.as_deref()) {
        return name;
    }
    let stem = entry
        .display_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(recovered_stem);
    let ext = if entry.save_format.as_ref().is_some_and(|format| format.plain_text) { "txt" } else { "md" };
    format!("{stem}.{ext}")
}

/// 顶部说明:1 个用单数文案,其余用复数模板(%d 替换为数量)。
pub fn introduction(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        singular.to_string()
    } else {
        plural.replace("%d", &count.to_string())
    }
}

fn file_name_of(path: Option<&str>) -> Option<String> {
    path.filter(|path| !path.is_empty())
        .and_then(|path| Path::new(path).file_name())
        .and_then(|name| name.to_str())
        .map(str::to_string)
}

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

fn save_failed(lang: &str, error: impl Display) -> String {
    crate::l10n::trf(lang, "保存失败：%@", &[&error])
}

fn present_alert(parent: &impl IsA<gtk::Window>, lang: &str, heading: &str) {
    let dialog = adw::MessageDialog::builder()
        .heading(heading)
        .transient_for(parent)
        .modal(true)
        .build();
    dialog.add_response("ok", &tr(lang, "好"));
    dialog.present();
}

/// 没有待恢复的快照时的提示(对齐 macOS showRecoveryDialog 的空分支)。
pub fn show_nothing_to_recover(window: &Rc<AppWindow>) {
    present_alert(
        window.gtk_window(),
        &window.language(),
        &tr(&window.language(), "未发现需要恢复的文件。"),
    );
}

/// 弹出恢复对话框;`entries` 为待恢复快照(调用方保证非空)。
/// 已有恢复对话框打开时把它提到前面,不重复弹。
pub fn show(window: &Rc<AppWindow>, entries: Vec<RecoveryEntry>) {
    let slot = window.recovery_dialog_slot();
    if let Some(open) = slot.borrow().as_ref().and_then(|weak| weak.upgrade()) {
        open.present();
        return;
    }

    let lang = window.language().to_string();
    let dialog = gtk::Dialog::builder()
        .title(tr(&lang, "恢复未保存的文档"))
        .transient_for(window.gtk_window())
        .modal(true)
        .default_width(640)
        .build();
    let intro = gtk::Label::builder()
        .halign(gtk::Align::Start)
        .margin_top(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let store = gtk::ListStore::new(&[glib::Type::STRING, glib::Type::STRING, glib::Type::STRING]);
    let view = gtk::TreeView::with_model(&store);
    for (column_index, title) in [tr(&lang, "名称"), tr(&lang, "时间"), tr(&lang, "原路径")]
        .into_iter()
        .enumerate()
    {
        let column = gtk::TreeViewColumn::new();
        column.set_title(&title);
        column.set_resizable(true);
        let text = gtk::CellRendererText::new();
        column.pack_start(&text, true);
        column.add_attribute(&text, "text", column_index as i32);
        view.append_column(&column);
    }
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(220)
        .hexpand(true)
        .vexpand(true)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(12)
        .child(&view)
        .build();
    let content = dialog.content_area();
    content.append(&intro);
    content.append(&scrolled);
    // 左起:打开、保存、另存为…、丢弃、全部丢弃、取消(对齐 macOS 按钮顺序);
    // 回车默认触发「另存为…」(macOS saveAsButton.keyEquivalent = "\r")。
    dialog.add_button(&tr(&lang, "打开"), gtk::ResponseType::Ok);
    dialog.add_button(&tr(&lang, "保存"), gtk::ResponseType::Accept);
    dialog.add_button(&tr(&lang, "另存为…"), gtk::ResponseType::Apply);
    dialog.add_button(&tr(&lang, "丢弃"), gtk::ResponseType::Reject);
    dialog.add_button(&tr(&lang, "全部丢弃"), gtk::ResponseType::Yes);
    dialog.add_button(&tr(&lang, "取消"), gtk::ResponseType::Cancel);
    dialog.set_default_response(gtk::ResponseType::Apply);

    let list = Rc::new(RecoveryList {
        entries: RefCell::new(newest_first(entries)),
        store: store.clone(),
        selection: view.selection(),
        intro: intro.clone(),
        window: window.clone(),
        lang: lang.clone(),
    });
    for entry in list.entries.borrow().iter() {
        let iter = store.append();
        let time = glib::DateTime::from_unix_local(entry.saved_at)
            .map(|saved| {
                saved
                    .format("%F %T")
                    .map(|text| text.to_string())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let name = display_name_of(entry, &tr(&lang, "未命名文档"));
        let original = original_path_of(entry, &tr(&lang, "（未保存）"));
        store.set(
            &iter,
            &[(0, &name), (1, &time), (2, &original)],
        );
    }

    {
        let list = list.clone();
        let dialog = dialog.downgrade();
        let selection = list.selection.clone();
        selection.connect_changed(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                refresh_availability(&list, &dialog);
            }
        });
    }
    // 双击一行等同「打开」。
    {
        let list = list.clone();
        let dialog = dialog.downgrade();
        view.connect_row_activated(move |_, path, _| {
            let Some(dialog) = dialog.upgrade() else {
                return;
            };
            let Some(row) = path.indices().first().map(|index| *index as usize) else {
                return;
            };
            open_entry(&list, &dialog, row);
        });
    }
    {
        let list = list.clone();
        dialog.connect_response(move |dialog, response| {
            let row = selected_index(&list);
            match response {
                gtk::ResponseType::Ok => {
                    if let Some(row) = row {
                        open_entry(&list, dialog, row);
                    }
                }
                gtk::ResponseType::Accept => {
                    if let Some(row) = row {
                        if save_to_original(&list, dialog, row) {
                            remove_entry(&list, dialog, row);
                        }
                    }
                }
                gtk::ResponseType::Apply => {
                    if let Some(row) = row {
                        prompt_save_as(&list, dialog, row);
                    }
                }
                gtk::ResponseType::Reject => {
                    if let Some(row) = row {
                        remove_entry(&list, dialog, row);
                    }
                }
                gtk::ResponseType::Yes => {
                    // 仅处理本次展示的记录，不能删除其他窗口或后来产生的快照。
                    for entry in list.entries.borrow().iter() {
                        if still_pending(&list, entry) {
                            discard_recovery(&crate::app::recovery_dir(), &entry.document_id);
                        }
                    }
                    dialog.close();
                }
                _ => dialog.close(),
            }
        });
    }
    {
        let window = window.clone();
        dialog.connect_close_request(move |_| {
            *window.recovery_dialog_slot().borrow_mut() = None;
            glib::Propagation::Proceed
        });
    }
    // 默认选中最新的一条(对齐 macOS 恢复窗口的初始选中),不依赖 GTK 的隐式行为。
    list.selection
        .select_path(&gtk::TreePath::from_indices(&[0]));
    refresh_availability(&list, &dialog);
    *slot.borrow_mut() = Some(dialog.downgrade());
    dialog.present();
}

struct RecoveryList {
    entries: RefCell<Vec<RecoveryEntry>>,
    store: gtk::ListStore,
    selection: gtk::TreeSelection,
    intro: gtk::Label,
    window: Rc<AppWindow>,
    lang: String,
}

fn button(dialog: &gtk::Dialog, response: gtk::ResponseType) -> Option<gtk::Button> {
    dialog
        .widget_for_response(response)
        .and_then(|widget| widget.downcast::<gtk::Button>().ok())
}

fn selected_index(list: &RecoveryList) -> Option<usize> {
    let (model, iter) = list.selection.selected()?;
    let path = model.path(&iter);
    path.indices().first().map(|index| *index as usize)
}

/// 按当前选中状态刷新说明文字与按钮可用性:打开/另存为…/丢弃需选中一行,
/// 「保存」另需该快照有原路径(对齐 macOS updateActionAvailability)。
fn refresh_availability(list: &RecoveryList, dialog: &gtk::Dialog) {
    let count = list.entries.borrow().len();
    list.intro.set_text(&introduction(
        count,
        &tr(&list.lang, "检测到 1 个未保存的文档。请选择要恢复的快照："),
        &tr(&list.lang, "检测到 %d 个未保存的文档。请选择要恢复的快照："),
    ));
    let selected = selected_index(list);
    let has_path = match selected {
        Some(row) => list
            .entries
            .borrow()
            .get(row)
            .and_then(|entry| entry.path.as_deref())
            .is_some_and(|path| !list.window.has_open_document(Path::new(path))),
        None => false,
    };
    for response in [
        gtk::ResponseType::Ok,
        gtk::ResponseType::Apply,
        gtk::ResponseType::Reject,
    ] {
        if let Some(button) = button(dialog, response) {
            button.set_sensitive(selected.is_some());
        }
    }
    if let Some(button) = button(dialog, gtk::ResponseType::Accept) {
        button.set_sensitive(has_path);
    }
}

// 对话框可能在多个窗口同时打开。其他窗口已经接管或改写的快照不可再处理。
fn still_pending(list: &RecoveryList, entry: &RecoveryEntry) -> bool {
    !list.window.recovery_in_use(&entry.document_id)
        && crate::data::recovery::read_recovery(&crate::app::recovery_dir(), &entry.document_id).as_ref() == Some(entry)
}

/// 打开只移除列表行。磁盘快照由恢复后的标签接管，保存或明确丢弃时再删除。
fn open_entry(list: &RecoveryList, dialog: &gtk::Dialog, row: usize) {
    let Some(entry) = list.entries.borrow().get(row).cloned() else { return };
    if !still_pending(list, &entry) || list.window.open_recovery_buffer(
        entry.path.as_deref().map(Path::new), entry.markdown, entry.save_format, Some(entry.document_id),
    ) {
        remove_row(list, dialog, row);
    }
}

/// 处理完一条:删除快照并移出列表;还有剩余则选中相邻行,否则关闭对话框
/// (对齐 macOS completeProcessing)。
fn remove_entry(list: &RecoveryList, dialog: &gtk::Dialog, row: usize) {
    if let Some(entry) = list.entries.borrow().get(row) {
        if still_pending(list, entry) {
            discard_recovery(&crate::app::recovery_dir(), &entry.document_id);
        }
    }
    remove_row(list, dialog, row);
}

fn remove_row(list: &RecoveryList, dialog: &gtk::Dialog, row: usize) {
    if row >= list.entries.borrow().len() { return; }
    list.entries.borrow_mut().remove(row);
    if let Some(iter) = list.store.iter_nth_child(None, row as i32) {
        list.store.remove(&iter);
    }
    let Some(next) = next_row_after_removing(row, list.entries.borrow().len()) else {
        dialog.close();
        return;
    };
    list.selection
        .select_path(&gtk::TreePath::from_indices(&[next as i32]));
    refresh_availability(list, dialog);
}

fn recovery_bytes(entry: &RecoveryEntry, original: Option<&[u8]>, dialog: &gtk::Dialog, lang: &str) -> Option<Vec<u8>> {
    match entry.encoded_bytes(original) {
        Ok(bytes) => Some(bytes),
        Err(name) => {
            present_alert(dialog, lang, &crate::l10n::trf(lang, "当前内容无法无损转换为 %@。", &[&name]));
            None
        }
    }
}

/// 「保存」:以恢复内容覆盖原文件并打开。原文件不存在等失败时弹提示,
/// 返回 false 让快照留在列表里。
fn save_to_original(list: &RecoveryList, dialog: &gtk::Dialog, row: usize) -> bool {
    let Some(entry) = list.entries.borrow().get(row).cloned() else {
        return false;
    };
    if !still_pending(list, &entry) { return true; }
    let Some(path) = entry.path.as_deref().map(PathBuf::from) else {
        return false;
    };
    if list.window.has_open_document(&path) {
        refresh_availability(list, dialog);
        return false;
    }
    // 恢复是用户明确选择覆盖原文件:以磁盘当前内容为冲突基线。
    let current = match read_document(&path) {
        Ok(current) => current,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            present_alert(dialog, &list.lang, &tr(&list.lang, "原文件已不存在"));
            return false;
        }
        Err(err) => {
            present_alert(dialog, &list.lang, &save_failed(&list.lang, err));
            return false;
        }
    };
    let Some(bytes) = recovery_bytes(&entry, Some(&current.bytes), dialog, &list.lang) else { return false };
    match write_document(&path, &bytes, &current) {
        Ok(()) => {
            list.window.open_document_in_tab(&path);
            true
        }
        Err(err) => {
            present_alert(dialog, &list.lang, &save_failed(&list.lang, err));
            false
        }
    }
}

/// 「另存为…」:选好路径后把恢复内容写成新文件并打开;文件选择器里取消则
/// 留在对话框。
fn prompt_save_as(list: &Rc<RecoveryList>, dialog: &gtk::Dialog, row: usize) {
    let Some(entry) = list.entries.borrow().get(row).cloned() else {
        return;
    };
    let file = gtk::FileDialog::new();
    file.set_initial_name(Some(&save_as_base_name(
        &entry,
        &tr(&list.lang, "恢复的文档"),
    )));
    let list = list.clone();
    let weak_dialog = dialog.downgrade();
    file.save(Some(dialog), None::<&gio::Cancellable>, move |result| {
        let Some(path) = result.ok().and_then(|file| file.path()) else {
            return;
        };
        let Some(dialog) = weak_dialog.upgrade() else {
            return;
        };
        if !still_pending(&list, &entry) { return; }
        let Some(row) = list.entries.borrow().iter().position(|candidate| candidate == &entry) else { return };
        if list.window.has_open_document(&path) {
            present_alert(&dialog, &list.lang, &tr(&list.lang, "目标文件已打开，请另选保存位置"));
            return;
        }
        // 文件选择器已就覆盖做过确认:新文件用空基线,已有文件以其当前内容为基线。
        let expected = read_document(&path).unwrap_or_default();
        let original = entry.path.as_deref().filter(|_| entry.save_format.is_none())
            .and_then(|path| read_document(Path::new(path)).ok());
        let Some(bytes) = recovery_bytes(&entry, original.as_ref().map(|file| file.bytes.as_slice()), &dialog, &list.lang) else { return };
        match write_document(&path, &bytes, &expected) {
            Ok(()) => {
                list.window.open_document_in_tab(&path);
                remove_entry(&list, &dialog, row);
            }
            Err(err) => present_alert(&dialog, &list.lang, &save_failed(&list.lang, err)),
        }
    });
}
