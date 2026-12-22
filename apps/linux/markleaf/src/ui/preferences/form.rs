// 偏好设置表单共用的薄包装:标题经 tr 取译文,控件直接改 AppSettings。
use std::rc::Rc;

use adw::prelude::*;

use crate::ui::window::AppWindow;

pub(super) fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

pub(super) fn tr_group(lang: &str, title: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().title(gtk::glib::markup_escape_text(&tr(lang, title))).build()
}

pub(super) fn tr_page(lang: &str, name: &str, title: &str, icon: &str) -> adw::PreferencesPage {
    adw::PreferencesPage::builder().name(name).title(tr(lang, title)).icon_name(icon).build()
}

pub(super) fn tr_switch(lang: &str, title: &str, on: bool, changed: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(tr(lang, title)).active(on).build();
    row.connect_active_notify(move |row| changed(row.is_active()));
    row
}

pub(super) fn tr_combo(
    lang: &str,
    title: &str,
    labels: &[String],
    selected: u32,
    changed: impl Fn(u32) + 'static,
) -> adw::ComboRow {
    let labels = labels.iter().map(String::as_str).collect::<Vec<_>>();
    let model = gtk::StringList::new(&labels);
    let row = adw::ComboRow::builder().title(tr(lang, title)).model(&model).selected(selected).build();
    row.connect_selected_notify(move |row| changed(row.selected()));
    row
}

pub(super) fn tr_spin(lang: &str, title: &str, value: f64, lower: f64, upper: f64, changed: impl Fn(i32) + 'static) -> adw::SpinRow {
    let adjustment = gtk::Adjustment::new(value, lower, upper, 1.0, 5.0, 0.0);
    let row = adw::SpinRow::builder().title(tr(lang, title)).adjustment(&adjustment).build();
    let adjustment_for_change = adjustment.clone();
    row.connect_output(move |_| false);
    adjustment.connect_value_changed(move |adjustment| changed(adjustment.value().round() as i32));
    let _ = adjustment_for_change;
    row
}

pub(super) fn tr_entry(lang: &str, title: &str, text: &str, changed: impl Fn(String) + 'static) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(tr(lang, title)).text(text).build();
    let commit = Rc::new(move |row: &adw::EntryRow| changed(row.text().to_string()));
    let apply = commit.clone();
    row.connect_apply(move |row| apply(row));
    let enter = commit.clone();
    row.connect_entry_activated(move |row| enter(row));
    row
}

pub(super) fn tr_action(lang: &str, title: &str, activated: impl Fn() + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(tr(lang, title)).activatable(true).build();
    row.connect_activated(move |_| activated());
    row
}

pub(super) fn tr_confirm(lang: &str, owner: &Rc<AppWindow>, heading: &str, on_accept: impl Fn() + 'static) {
    let dialog = adw::MessageDialog::builder()
        .heading(tr(lang, heading))
        .transient_for(owner.gtk_window())
        .modal(true)
        .build();
    dialog.add_response("cancel", &tr(lang, "取消"));
    dialog.add_response("accept", &tr(lang, "确定"));
    dialog.set_response_appearance("accept", adw::ResponseAppearance::Destructive);
    let lang = lang.to_string();
    dialog.connect_response(None, move |dialog, response| {
        if response == "accept" {
            on_accept();
        }
        let _ = lang;
        dialog.close();
    });
    dialog.present();
}


/// 保存并广播:归一化、写盘、发给所有窗口的所有标签。
pub(super) fn commit(owner: &Rc<AppWindow>) {
    owner.settings().borrow_mut().normalize();
    crate::app::persist_settings(&owner.settings().borrow());
    owner.apply_preferences_to_all();
    owner.set_status(&owner.tr_text("已保存"));
}
