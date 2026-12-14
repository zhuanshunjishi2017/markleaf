// 快捷键窗口:列出默认表里的全部命令与当前键位,支持录制、清除与恢复默认。
// 键位存进 settings.shortcuts(命令 → accel;空串表示清掉了这个快捷键),改完立刻重挂加速键。
use std::rc::Rc;

use adw::prelude::*;

use crate::ui::window::AppWindow;

use gtk::glib;

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 快捷键的显示写法:去掉 GTK 的尖括号修饰,换成 Ctrl+Shift+S 这种。
/// 键名也换成界面上常见的写法(grave → `、Page_Up → Page Up 等)。
pub fn display_accel(accel: &str) -> String {
    let mut text = accel.to_string();
    for (from, to) in [("<Control>", "Ctrl+"), ("<Shift>", "Shift+"), ("<Alt>", "Alt+"), ("<Super>", "Super+")] {
        text = text.replace(from, to);
    }
    let (prefix, key) = match text.rfind('+') {
        Some(index) => text.split_at(index + 1),
        None => ("", text.as_str()),
    };
    let key = match key {
        "grave" => "`",
        "plus" => "+",
        "minus" => "-",
        "equal" => "=",
        "space" => "Space",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "semicolon" => ";",
        "apostrophe" => "'",
        "bracketleft" => "[",
        "bracketright" => "]",
        "backslash" => "\\",
        "Page_Up" => "Page Up",
        "Page_Down" => "Page Down",
        "BackSpace" => "Backspace",
        "Return" => "Enter",
        "Escape" => "Esc",
        other => other,
    };
    // 单个字母按 macOS 的写法显示成大写(S 而不是 s);不是字母的原样保留。
    let mut result = String::with_capacity(text.len() + 4);
    result.push_str(prefix);
    if key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphabetic()) {
        result.extend(key.chars().flat_map(char::to_uppercase));
    } else {
        result.push_str(key);
    }
    result
}

/// 打开快捷键窗口。每次改动都重建列表,冲突时在录制框里提示。
pub fn show(owner: Rc<AppWindow>) {
    let lang = owner.language();
    let window = adw::Window::builder()
        .title(tr(&lang, "快捷键…"))
        .transient_for(owner.gtk_window())
        .modal(true)
        .default_width(560)
        .default_height(620)
        .build();
    let header = gtk::HeaderBar::new();
    let reset = gtk::Button::with_label(&tr(&lang, "恢复默认"));
    let close = gtk::Button::with_label(&tr(&lang, "完成"));
    close.add_css_class("suggested-action");
    header.pack_start(&reset);
    header.pack_end(&close);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("boxed-list");
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&scroll));
    window.set_content(Some(&toolbar));

    fill_list(&owner, &list, &window);

    {
        let owner = owner.clone();
        let list = list.clone();
        let window = window.clone();
        reset.connect_clicked(move |_| {
            owner.settings().borrow_mut().shortcuts.clear();
            persist_and_reapply(&owner);
            fill_list(&owner, &list, &window);
        });
    }
    let window_for_close = window.clone();
    close.connect_clicked(move |_| window_for_close.close());
    window.present();
}

/// 按当前设置重建整张列表。
fn fill_list(owner: &Rc<AppWindow>, list: &gtk::ListBox, window: &adw::Window) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let lang = owner.language();
    let table = crate::app::shortcuts(&owner.settings().borrow());
    for command in crate::ui::shortcuts::COMMANDS {
        let title = crate::ui::shortcuts::command_title(command);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.set_margin_top(6);
        row.set_margin_bottom(6);
        row.set_margin_start(10);
        row.set_margin_end(10);
        let name = gtk::Label::builder().label(tr(&lang, title)).hexpand(true).halign(gtk::Align::Start).build();
        let accel = table.accel_for(command).unwrap_or_default();
        let key = gtk::Label::builder()
            .label(display_accel(&accel))
            .halign(gtk::Align::End)
            .width_chars(18)
            .css_classes(["dim-label"])
            .build();
        row.append(&name);
        row.append(&key);
        let record = gtk::Button::with_label(&tr(&lang, "录制"));
        record.add_css_class("flat");
        {
            let owner = owner.clone();
            let window = window.clone();
            let list = list.clone();
            let command = command.to_string();
            record.connect_clicked(move |_| record_shortcut(&owner, &window, &command, &list));
        }
        let clear = gtk::Button::with_label(&tr(&lang, "清除"));
        clear.add_css_class("flat");
        {
            let owner = owner.clone();
            let list = list.clone();
            let window = window.clone();
            let command = command.to_string();
            clear.connect_clicked(move |_| {
                {
                    let settings_handle = owner.settings();
                    let mut settings = settings_handle.borrow_mut();
                    settings.shortcuts.insert(command.clone(), String::new());
                }
                persist_and_reapply(&owner);
                fill_list(&owner, &list, &window);
            });
        }
        row.append(&record);
        row.append(&clear);
        list.append(&row);
    }
}

fn persist_and_reapply(owner: &Rc<AppWindow>) {
    crate::app::persist_settings(&owner.settings().borrow());
    owner.reapply_shortcuts();
}

/// 录制框:按下带修饰键的组合就生效;Esc 取消;冲突留在框里提示。
fn record_shortcut(owner: &Rc<AppWindow>, parent: &adw::Window, command: &str, list: &gtk::ListBox) {
    let lang = owner.language();
    let dialog = adw::Window::builder()
        .title(tr(&lang, "录制"))
        .transient_for(parent)
        .modal(true)
        .default_width(360)
        .build();
    let header = gtk::HeaderBar::new();
    let cancel = gtk::Button::with_label(&tr(&lang, "取消"));
    header.pack_end(&cancel);
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 10);
    box_.set_valign(gtk::Align::Center);
    box_.set_margin_top(24);
    box_.set_margin_bottom(24);
    box_.set_margin_start(18);
    box_.set_margin_end(18);
    let prompt = gtk::Label::new(Some(&tr(&lang, "请按下新的快捷键")));
    let hint = gtk::Label::new(Some(&tr(&lang, "请按 F1–F24，或同时按住 Ctrl、Alt 或 Shift")));
    hint.add_css_class("dim-label");
    let error = gtk::Label::new(Some(&tr(&lang, "按下 Esc 取消")));
    error.add_css_class("dim-label");
    box_.append(&prompt);
    box_.append(&hint);
    box_.append(&error);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&box_));
    dialog.set_content(Some(&toolbar));

    let window = dialog.clone();
    cancel.connect_clicked(move |_| window.close());

    let owner_for_keys = owner.clone();
    let dialog_for_keys = dialog.clone();
    let list_for_keys = list.clone();
    let parent_for_keys = parent.clone();
    let error_for_keys = error.clone();
    let command = command.to_string();
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        use gtk::gdk::ModifierType;
        if key == gtk::gdk::Key::Escape {
            dialog_for_keys.close();
            return glib::Propagation::Stop;
        }
        // 只按修饰键不算一个快捷键。
        if matches!(key, gtk::gdk::Key::Control_L | gtk::gdk::Key::Control_R | gtk::gdk::Key::Shift_L | gtk::gdk::Key::Shift_R | gtk::gdk::Key::Alt_L | gtk::gdk::Key::Alt_R | gtk::gdk::Key::Super_L | gtk::gdk::Key::Super_R) {
            return glib::Propagation::Stop;
        }
        let interesting = modifiers & (ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK | ModifierType::ALT_MASK);
        if interesting.is_empty() && !(gtk::gdk::Key::F1..=gtk::gdk::Key::F24).contains(&key) {
            error_for_keys.set_text(&tr(&owner_for_keys.language(), "请按 F1–F24，或同时按住 Ctrl、Alt 或 Shift"));
            return glib::Propagation::Stop;
        }
        let accel = gtk::accelerator_name(key, interesting).to_string();
        let mut table = crate::app::shortcuts(&owner_for_keys.settings().borrow());
        match table.bind(&command, &accel) {
            Ok(()) => {
                {
                    let settings_handle = owner_for_keys.settings();
                    let mut settings = settings_handle.borrow_mut();
                    settings.shortcuts = table.custom_bindings().clone();
                }
                persist_and_reapply(&owner_for_keys);
                fill_list(&owner_for_keys, &list_for_keys, &parent_for_keys);
                dialog_for_keys.close();
            }
            Err(conflict) => {
                let title = crate::ui::shortcuts::command_title(&conflict.command);
                let message = owner_for_keys.tr_fmt("快捷键已被「%@」使用", &[&tr(&owner_for_keys.language(), title)]);
                error_for_keys.set_text(&message);
            }
        }
        glib::Propagation::Stop
    });
    dialog.add_controller(keys);
    dialog.present();
}

#[cfg(test)]
mod tests {
    use super::display_accel;

    #[test]
    fn accels_are_displayed_without_gtk_brackets() {
        assert_eq!(display_accel("<Control><Shift>S"), "Ctrl+Shift+S");
        assert_eq!(display_accel("<Control><Alt>grave"), "Ctrl+Alt+`");
        assert_eq!(display_accel("<Shift><Alt>f"), "Shift+Alt+F");
        // 单个字母统一大写;不是单个字母的键名原样显示。
        assert_eq!(display_accel("<Control>s"), "Ctrl+S");
        assert_eq!(display_accel("F8"), "F8");
        // 符号键与命名键换成界面上的写法。
        assert_eq!(display_accel("<Control>plus"), "Ctrl++");
        assert_eq!(display_accel("<Control>Page_Up"), "Ctrl+Page Up");
        assert_eq!(display_accel("<Control>Return"), "Ctrl+Enter");
    }
}
