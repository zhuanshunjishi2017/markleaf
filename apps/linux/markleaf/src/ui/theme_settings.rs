// 主题设置(对齐 macOS 的 ThemeSettingsWindowController):颜色主题与排版样式两页,
// 点选即生效;与操作系统同步时按默认浅色 / 深色主题跟随外观;配色可以导入用户主题。
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use crate::export::styles::{self, ColorTheme};
use crate::ui::window::AppWindow;

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 立即生效:存盘并让所有窗口重发样式(与偏好设置的提交同一条路)。
fn persist_and_apply(owner: &Rc<AppWindow>) {
    owner.settings().borrow_mut().normalize();
    crate::app::persist_settings(&owner.settings().borrow());
    owner.apply_preferences_to_all();
}

/// 打开主题设置窗口。每次改动重建对应页的列表,选中态与控件状态随之刷新。
pub fn show(owner: Rc<AppWindow>) {
    let lang = owner.language();
    let window = adw::Window::builder()
        .title(tr(&lang, "主题设置"))
        .transient_for(owner.gtk_window())
        .modal(true)
        .default_width(640)
        .default_height(480)
        .build();
    let header = gtk::HeaderBar::new();
    let done = gtk::Button::with_label(&tr(&lang, "完成"));
    done.add_css_class("suggested-action");
    header.pack_end(&done);

    let colors = gtk::Box::new(gtk::Orientation::Vertical, 18);
    colors.set_margin_top(12);
    colors.set_margin_bottom(18);
    colors.set_margin_start(12);
    colors.set_margin_end(12);
    let styles_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    styles_box.set_margin_top(12);
    styles_box.set_margin_bottom(18);
    styles_box.set_margin_start(12);
    styles_box.set_margin_end(12);

    let stack = adw::ViewStack::new();
    let switcher = adw::ViewSwitcher::builder()
        .stack(&stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();
    header.set_title_widget(Some(&switcher));

    fill_colors(&owner, &colors, &styles_box);
    fill_styles(&owner, &styles_box);
    stack.add_titled_with_icon(&scroll(&colors), Some("colors"), &tr(&lang, "颜色主题"), "color-select-symbolic");
    stack.add_titled_with_icon(&scroll(&styles_box), Some("styles"), &tr(&lang, "排版样式"), "font-select-symbolic");
    stack.set_visible_child_name("colors");

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&stack));
    window.set_content(Some(&toolbar));
    let window_for_done = window.downgrade();
    done.connect_clicked(move |_| {
        if let Some(window) = window_for_done.upgrade() { window.close(); }
    });
    window.present();
}

fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(child)
        .build()
}

/// 关闭系统同步时将当前有效配色保留为手动配色。
pub(super) fn set_follow_system(owner: &AppWindow, enabled: bool) {
    let rendered = owner.current_theme_id();
    let handle = owner.settings();
    let mut settings = handle.borrow_mut();
    if settings.follow_system_theme && !enabled {
        if let Some(id) = rendered {
            settings.color_theme = id;
        }
    }
    settings.follow_system_theme = enabled;
}

fn fill_colors(owner: &Rc<AppWindow>, container: &gtk::Box, styles_box: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    let lang = owner.language();
    let settings = owner.settings().borrow().clone();
    let effective = owner.current_theme_id();
    let catalog = styles::global();

    let light_group = adw::PreferencesGroup::builder().title(tr(&lang, "浅色")).build();
    let dark_group = adw::PreferencesGroup::builder().title(tr(&lang, "深色")).build();
    let grid = || gtk::FlowBox::builder()
        .homogeneous(true)
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(1)
        .max_children_per_line(4)
        .column_spacing(6)
        .row_spacing(6)
        .build();
    let light_grid = grid();
    let dark_grid = grid();
    light_group.add(&light_grid);
    dark_group.add(&dark_grid);
    let mut light_count = 0;
    let mut checks = Vec::new();
    let mut rows = Vec::new();
    let mut dark_count = 0;
    for theme in &catalog.color_themes {
        let grid = if theme.is_dark { &dark_grid } else { &light_grid };
        if theme.is_dark {
            dark_count += 1;
        } else {
            light_count += 1;
        }
        let (row, check) = theme_row(theme, &lang, effective.as_deref(), !settings.follow_system_theme);
        checks.push((theme.id.clone(), check));
        rows.push((theme.id.clone(), row.clone()));
        let card = gtk::ListBox::new();
        card.set_selection_mode(gtk::SelectionMode::None);
        card.add_css_class("boxed-list");
        card.append(&row);
        grid.insert(&card, -1);
    }
    if light_count > 0 {
        container.append(&light_group);
    }
    if dark_count > 0 {
        container.append(&dark_group);
    }

    // 跟随系统:打开时按系统深浅在默认浅色 / 深色主题之间切;关闭时保留当前配色。
    let system_group = adw::PreferencesGroup::builder().title(tr(&lang, "外观")).build();
    let follow = adw::SwitchRow::builder()
        .title(tr(&lang, "与操作系统同步"))
        .active(settings.follow_system_theme)
        .build();
    system_group.add(&follow);
    let light_themes: Vec<(String, String)> =
        catalog.color_themes.iter().filter(|theme| !theme.is_dark).map(|theme| (theme.id.clone(), tr(&lang, &theme.display_name))).collect();
    let dark_themes: Vec<(String, String)> =
        catalog.color_themes.iter().filter(|theme| theme.is_dark).map(|theme| (theme.id.clone(), tr(&lang, &theme.display_name))).collect();
    let light_combo = combo_row(
        &tr(&lang, "默认浅色主题"),
        &light_themes,
        light_themes.iter().position(|(id, _)| id == &settings.default_light_theme_id).unwrap_or(0),
    );
    let dark_combo = combo_row(
        &tr(&lang, "默认深色主题"),
        &dark_themes,
        dark_themes.iter().position(|(id, _)| id == &settings.default_dark_theme_id).unwrap_or(0),
    );
    light_combo.set_sensitive(settings.follow_system_theme);
    dark_combo.set_sensitive(settings.follow_system_theme);
    light_combo.set_visible(settings.follow_system_theme);
    dark_combo.set_visible(settings.follow_system_theme);
    system_group.add(&light_combo);
    system_group.add(&dark_combo);
    container.prepend(&system_group);

    let update_checks = {
        let owner = owner.clone();
        move || {
            let current = owner.current_theme_id();
            for (id, check) in &checks {
                set_checked(check, current.as_ref() == Some(id));
            }
        }
    };
    for (id, row) in &rows {
        let id = id.clone();
        let owner = owner.clone();
        let update_checks = update_checks.clone();
        row.connect_activated(move |_| {
            let handle = owner.settings();
            if handle.borrow().follow_system_theme { return; }
            handle.borrow_mut().color_theme = id.clone();
            persist_and_apply(&owner);
            update_checks();
        });
    }
    {
        let owner = owner.clone();
        let light = light_combo.clone();
        let dark = dark_combo.clone();
        let update_checks = update_checks.clone();
        follow.connect_active_notify(move |switch| {
            let enabled = switch.is_active();
            set_follow_system(&owner, enabled);
            for combo in [&light, &dark] {
                combo.set_sensitive(enabled);
                combo.set_visible(enabled);
            }
            for (_, row) in &rows {
                row.set_sensitive(!enabled);
            }
            persist_and_apply(&owner);
            update_checks();
        });
    }
    {
        let owner = owner.clone();
        let update_checks = update_checks.clone();
        light_combo.connect_selected_notify(move |row| {
            if let Some((id, _)) = light_themes.get(row.selected() as usize) {
                owner.settings().borrow_mut().default_light_theme_id = id.clone();
                persist_and_apply(&owner);
                update_checks();
            }
        });
    }
    {
        let owner = owner.clone();
        dark_combo.connect_selected_notify(move |row| {
            if let Some((id, _)) = dark_themes.get(row.selected() as usize) {
                owner.settings().borrow_mut().default_dark_theme_id = id.clone();
                persist_and_apply(&owner);
                update_checks();
            }
        });
    }

    let actions = adw::PreferencesGroup::new();
    let owner_for_add = owner.clone();
    let colors_for_add = container.downgrade();
    let styles_for_add = styles_box.clone();
    actions.add(&action_row(&tr(&lang, "添加主题…"), move || {
        let Some(colors_for_add) = colors_for_add.upgrade() else { return };
        prompt_import(&owner_for_add, &colors_for_add, &styles_for_add);
    }));
    let owner_for_folder = owner.clone();
    actions.add(&action_row(&tr(&lang, "打开主题文件夹…"), move || {
        open_theme_folder(&owner_for_folder);
    }));
    container.append(&actions);
}

// Keep the same requisition for every card, even when the longest title is checked.
fn set_checked(check: &gtk::Image, selected: bool) {
    check.set_opacity(if selected { 1.0 } else { 0.0 });
}

fn theme_row(
    theme: &ColorTheme,
    lang: &str,
    effective: Option<&str>,
    enabled: bool,
) -> (adw::ActionRow, gtk::Image) {
    let row = adw::ActionRow::builder()
        .title(tr(lang, &theme.display_name))
        .activatable(true)
        .build();
    // 跟随系统时手动配色不可选(对齐 macOS:themeTable.isEnabled = !followsSystem)。
    row.set_sensitive(enabled);
    row.set_title_lines(1);
    row.set_tooltip_text(Some(&tr(lang, &theme.display_name)));
    row.add_prefix(&swatch(theme));
    let check = gtk::Image::from_icon_name("object-select-symbolic");
    set_checked(&check, effective == Some(theme.id.as_str()));
    row.add_suffix(&check);
    (row, check)
}

/// 按主题的实际颜色绘制侧栏、标题和正文。
fn swatch(theme: &ColorTheme) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(50);
    area.set_content_height(28);
    area.set_valign(gtk::Align::Center);
    let background = styles::css_color(&theme.css, "--bg-primary").unwrap_or((1.0, 1.0, 1.0));
    let sidebar = styles::css_color(&theme.css, "--bg-secondary").unwrap_or(background);
    let text = styles::css_color(&theme.css, "--text-primary")
        .unwrap_or(if theme.is_dark { (0.9, 0.9, 0.9) } else { (0.16, 0.16, 0.16) });
    let accent = styles::css_color(&theme.css, "--theme-light").unwrap_or((0.0, 0.47, 0.9));
    let border = if theme.is_dark { (1.0, 1.0, 1.0) } else { (0.0, 0.0, 0.0) };
    area.set_draw_func(move |_, cr, width, height| {
        let width = f64::from(width);
        let height = f64::from(height);
        rounded_rect(cr, 0.5, 0.5, width - 1.0, height - 1.0, 4.0);
        let _ = cr.save();
        cr.clip();
        cr.scale(width / 68.0, height / 36.0);
        for (color, x, y, w, h) in [
            (background, 0.0, 0.0, 68.0, 36.0),
            (sidebar, 0.0, 0.0, 20.0, 36.0),
            (accent, 5.0, 6.0, 10.0, 2.0),
            (text, 26.0, 6.0, 21.0, 3.0),
            (text, 26.0, 15.0, 36.0, 2.0),
            (text, 26.0, 21.0, 32.0, 2.0),
            (text, 26.0, 27.0, 24.0, 2.0),
        ] {
            cr.set_source_rgb(color.0, color.1, color.2);
            cr.rectangle(x, y, w, h);
            let _ = cr.fill();
        }
        let _ = cr.restore();
        rounded_rect(cr, 0.5, 0.5, width - 1.0, height - 1.0, 4.0);
        cr.set_source_rgba(border.0, border.1, border.2, 0.3);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    area
}

fn rounded_rect(cr: &gtk::cairo::Context, x: f64, y: f64, width: f64, height: f64, radius: f64) {
    let radius = radius.min(width / 2.0).min(height / 2.0);
    cr.new_sub_path();
    cr.arc(x + width - radius, y + radius, radius, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + width - radius, y + height - radius, radius, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + radius, y + height - radius, radius, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + radius, y + radius, radius, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
    cr.close_path();
}

fn combo_row(title: &str, themes: &[(String, String)], selected: usize) -> adw::ComboRow {
    let row = adw::ComboRow::builder().title(title).build();
    let names: Vec<&str> = themes.iter().map(|(_, name)| name.as_str()).collect();
    row.set_model(Some(&gtk::StringList::new(&names)));
    row.set_selected(selected as u32);
    row
}

/// 排版样式页:每条样式点选即生效;缺可选字体的样式带警告图标与缺字体说明。
fn fill_styles(owner: &Rc<AppWindow>, container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    let lang = owner.language();
    let catalog = styles::global();
    let settings = owner.settings().borrow().clone();
    let mut installed = installed_font_families(container);
    for pack in crate::fonts::PACKS.iter().filter(|pack| crate::fonts::status(pack) == crate::fonts::Status::Installed) {
        installed.extend(pack.families().into_iter().map(str::to_lowercase));
    }
    let installed_check = |family: &str| installed.contains(&family.to_lowercase());

    let group = adw::PreferencesGroup::builder().title(tr(&lang, "排版样式")).build();
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    group.add(&list);
    for style in &catalog.styles {
        let missing = styles::missing_optional_fonts(&style.id, &installed_check);
        let selected = style.id == settings.markdown_style;
        let row = gtk::ListBoxRow::new();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal).spacing(12)
            .margin_start(14).margin_end(14).height_request(72).build();
        let grid = gtk::Grid::builder().column_homogeneous(true).hexpand(true)
            .valign(gtk::Align::Center).build();
        let info = gtk::Box::new(gtk::Orientation::Vertical, 2);
        info.set_valign(gtk::Align::Center);
        info.set_margin_end(12);
        let title = tr(&lang, &style.display_name);
        let name = gtk::Label::builder().label(&title).xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End).build();
        name.set_tooltip_text(Some(&title));
        if selected {
            name.add_css_class("heading");
        }
        info.append(&name);
        if !missing.is_empty() {
            let families: Vec<&str> = missing.iter().flat_map(|families| families.iter().copied()).collect();
            let warning = gtk::Button::new();
            warning.set_halign(gtk::Align::Start);
            warning.add_css_class("flat");
            warning.add_css_class("warning");
            warning.set_tooltip_text(Some(&owner.tr_fmt("缺少字体：%@", &[&families.join("、")])));
            let hint = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            hint.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            let caption = gtk::Label::new(Some(&tr(&lang, "缺少字体")));
            caption.add_css_class("caption");
            hint.append(&caption);
            warning.set_child(Some(&hint));
            let owner = owner.clone();
            let container = container.downgrade();
            warning.connect_clicked(move |_| {
                if let Some(container) = container.upgrade() {
                    manage_fonts(&owner, &container);
                }
            });
            info.append(&warning);
        }
        grid.attach(&info, 0, 0, 2, 1);
        let family = match style.id.as_str() {
            "minimal" | "sans" => "Sans",
            "notebook" => "LXGW WenKai,KaiTi,cursive",
            "magazine" => "Georgia,DejaVu Serif,serif",
            "latex" => "Latin Modern Roman,CMU Serif,Times New Roman,serif",
            "retro-print" => "KingHwaOldSong,Huiwen-mincho,serif",
            _ => "serif",
        };
        let preview = gtk::Box::new(gtk::Orientation::Vertical, 2);
        preview.set_valign(gtk::Align::Center);
        for markup in [
            format!(r#"<span font_family="{family}"><b><big>MarkLeaf</big></b></span>"#),
            format!(r#"<span font_family="{family}">山川与湖泊 · Ink &amp; Paper</span>  <tt>x = 42</tt>"#),
        ] {
            let line = gtk::Label::builder().xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End).build();
            line.set_markup(&markup);
            preview.append(&line);
        }
        grid.attach(&preview, 2, 0, 3, 1);
        content.append(&grid);
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.add_css_class("accent");
        set_checked(&check, selected);
        content.append(&check);
        row.set_child(Some(&content));
        list.append(&row);
    }
    {
        let owner = owner.clone();
        let container = container.downgrade();
        list.connect_row_activated(move |_, row| {
            let Some(container) = container.upgrade() else { return };
            let Some(style) = catalog.styles.get(row.index() as usize) else { return };
            owner.settings().borrow_mut().markdown_style = style.id.clone();
            persist_and_apply(&owner);
            fill_styles(&owner, &container);
        });
    }
    container.append(&group);

    // 当前排版的缺字体提示(与 macOS 的 missingFontsLabel 同位)。
    let missing_current = styles::missing_optional_fonts(&settings.markdown_style, &installed_check);
    let label = gtk::Label::new(None);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.add_css_class("dim-label");
    if missing_current.is_empty() {
        label.set_visible(false);
    } else {
        label.set_text(&owner.tr_fmt("当前排版缺少 %d 个字体包。", &[&missing_current.len()]));
    }
    container.append(&label);

    let manage = adw::PreferencesGroup::new();
    let owner = owner.clone();
    let container_ref = container.downgrade();
    manage.add(&action_row(&tr(&lang, "管理可选字体…"), move || {
        let Some(container) = container_ref.upgrade() else { return };
        manage_fonts(&owner, &container);
    }));
    container.append(&manage);
}

fn manage_fonts(owner: &Rc<AppWindow>, container: &gtk::Box) {
    let parent = container.root().and_downcast::<gtk::Window>();
    let parent = parent.as_ref().unwrap_or(owner.gtk_window().upcast_ref());
    let container = container.downgrade();
    let callback_owner = owner.clone();
    super::optional_fonts::show(owner, parent, move || {
        if let Some(container) = container.upgrade() {
            fill_styles(&callback_owner, &container);
        }
    });

}

/// 已安装字体家族(小写);缺字体判定按 Pango 的字体现状来。
fn installed_font_families(widget: &impl IsA<gtk::Widget>) -> std::collections::HashSet<String> {
    let Some(font_map) = widget.pango_context().font_map() else {
        return std::collections::HashSet::new();
    };
    font_map.list_families().into_iter().map(|family| family.name().to_string().to_lowercase()).collect()
}

fn action_row(label: &str, on_activate: impl Fn() + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(label).activatable(true).build();
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.connect_activated(move |_| on_activate());
    row
}

/// 「添加主题…」:选一个 colors-*.css,校验后复制到用户主题目录并重新装配样式。
fn prompt_import(owner: &Rc<AppWindow>, colors_box: &gtk::Box, styles_box: &gtk::Box) {
    let lang = owner.language();
    let dialog = gtk::FileDialog::builder().title(tr(&lang, "选择主题 CSS 文件")).build();
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("CSS"));
    filter.add_pattern("*.css");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&filter));
    let parent = owner.gtk_window().clone();
    let owner = owner.clone();
    let colors_box = colors_box.clone();
    let styles_box_for_import = styles_box.clone();
    dialog.open(Some(&parent), None::<&gio::Cancellable>, move |result| {
        let Ok(file) = result else { return };
        let Some(source) = file.path() else { return };
        import_theme(&owner, &source, &colors_box, &styles_box_for_import);
    });
}

fn import_theme(owner: &Rc<AppWindow>, source: &std::path::Path, colors_box: &gtk::Box, styles_box: &gtk::Box) {
    let lang = owner.language();
    let Some(name) = source.file_name().and_then(|name| name.to_str()).map(str::to_string) else { return };
    let invalid = || {
        crate::ui::dialogs::alert(owner.gtk_window(), &tr(&lang, "不是有效的主题文件"), &lang);
    };
    if !styles::is_theme_file_name(&name) {
        invalid();
        return;
    }
    let Ok(css) = std::fs::read_to_string(source) else {
        invalid();
        return;
    };
    if !styles::has_theme_content(&css) {
        invalid();
        return;
    }
    let directory = crate::app::user_themes_dir();
    if let Err(error) = std::fs::create_dir_all(&directory) {
        let heading = owner.tr_fmt("无法复制主题文件：%@", &[&error]);
        crate::ui::dialogs::alert(owner.gtk_window(), &heading, &lang);
        return;
    }
    let destination = directory.join(&name);
    if !destination.exists() {
        copy_theme(owner, source, &destination, &name, colors_box, styles_box);
        return;
    }
    let heading = owner.tr_fmt("主题文件“%@”已存在，是否覆盖？", &[&name]);
    let dialog = adw::AlertDialog::builder().heading(heading).build();
    dialog.add_response("cancel", &tr(&lang, "取消"));
    dialog.add_response("overwrite", &tr(&lang, "覆盖"));
    dialog.set_response_appearance("overwrite", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let parent = owner.gtk_window().clone();
    let owner = owner.clone();
    let source = source.to_path_buf();
    let colors_box = colors_box.clone();
    let styles_box = styles_box.clone();
    dialog.connect_response(None, move |_, response| {
        if response == "overwrite" {
            copy_theme(&owner, &source, &destination, &name, &colors_box, &styles_box);
        }
    });
    dialog.present(Some(&parent));
}

fn copy_theme(
    owner: &Rc<AppWindow>,
    source: &std::path::Path,
    destination: &std::path::Path,
    name: &str,
    colors_box: &gtk::Box,
    styles_box: &gtk::Box,
) {
    match std::fs::copy(source, destination) {
        Ok(_) => {
            styles::reload(&[crate::app::styles_root(), crate::app::user_themes_dir()]);
            owner.apply_preferences_to_all();
            owner.set_status(&owner.tr_fmt("已添加主题：%@", &[&name]));
            fill_colors(owner, colors_box, styles_box);
            fill_styles(owner, styles_box);
        }
        Err(error) => {
            let heading = owner.tr_fmt("无法复制主题文件：%@", &[&error]);
            crate::ui::dialogs::alert(owner.gtk_window(), &heading, &owner.language());
        }
    }
}

fn open_theme_folder(owner: &Rc<AppWindow>) {
    let directory = crate::app::user_themes_dir();
    if std::fs::create_dir_all(&directory).is_err() {
        crate::ui::dialogs::alert(owner.gtk_window(), &owner.tr_text("未找到主题样式文件夹"), &owner.language());
        return;
    }
    let uri = gio::File::for_path(&directory).uri().to_string();
    let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
}
