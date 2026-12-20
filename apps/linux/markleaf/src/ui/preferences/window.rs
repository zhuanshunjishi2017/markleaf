// 五页偏好设置:所有控件直接写共享 AppSettings,合法编辑结束时立即生效并存盘。
// 依赖三个子窗口的条目在后续批次接入;这一批只放现在能完整生效的设置。
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use super::form::*;
use super::model::*;
use crate::data::settings::AppSettings;
use crate::documents::controller::ENCODING_CHOICES;
use crate::ui::window::AppWindow;

fn directory_row(lang: &str, owner: &Rc<AppWindow>, path: String, changed: impl Fn(String) + 'static) -> adw::EntryRow {
    let row = tr_entry(lang, "默认目录", &path, changed);
    let browse = gtk::Button::builder().label(tr(lang, "浏览…")).has_frame(false).build();
    let owner_for_browse = owner.clone();
    let row_for_browse = row.clone();
    browse.connect_clicked(move |_| {
        let dialog = gtk::FileDialog::new();
        dialog.set_title(&tr(&owner_for_browse.language(), "默认目录"));
        let owner = owner_for_browse.clone();
        let row = row_for_browse.clone();
        dialog.select_folder(Some(owner.gtk_window()), None::<&gio::Cancellable>, move |result| {
            if let Some(path) = result.ok().and_then(|file| file.path()) {
                row.set_text(&path.to_string_lossy());
                row.activate();
            }
        });
    });
    row.add_suffix(&browse);
    row
}

fn reset_row(lang: &str, owner: &Rc<AppWindow>, window: &adw::PreferencesWindow) -> adw::ActionRow {
    let owner = owner.clone();
    let window = window.downgrade();
    let row = tr_action(lang, "恢复默认设置", move || {
        let Some(window) = window.upgrade() else { return };
        let target = owner.clone();
        tr_confirm(&owner.language(), &owner, "确定要将所有首选项恢复为默认值吗？", move || {
            let handle = target.settings();
            {
                let mut settings = handle.borrow_mut();
                for page in PreferencesPage::ALL {
                    restore_page_defaults(&mut settings, page);
                }
            }
            crate::app::persist_settings(&handle.borrow());
            let language = target.language();
            target.apply_preferences_to_all();
            target.set_status(&target.tr_text("已恢复默认设置"));
            // 切换语言时 apply_preferences 已安排重建窗口。
            if language == target.language() {
                target.preferences_closed(&window);
                window.close();
                let owner = target.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                    owner.show_preferences(PreferencesPage::General.index());
                });
            }
        });
    });
    row.set_subtitle(&tr(lang, "将所有首选项恢复为默认值，保留最近项目、会话和自定义快捷键。"));
    row
}

fn file_page(lang: &str, owner: &Rc<AppWindow>, settings: &AppSettings) -> adw::PreferencesPage {
    let page = tr_page(lang, "file", "文件", "document-open-symbolic");
    let startup = tr_group(lang, "启动");
    let owner_for_startup = owner.clone();
    startup.add(&tr_combo(
        lang,
        "启动操作",
        &["新建空白文档", "恢复最后工作区", "恢复完整会话"].map(|key| tr(lang, key)),
        startup_action_index(settings.startup_action),
        move |index| {
            owner_for_startup.settings().borrow_mut().startup_action = startup_action_at(index);
            commit(&owner_for_startup);
        },
    ));
    use crate::data::settings::ExternalFileOpenMode;
    let labels = [
        tr(lang, "在新窗口中打开"),
        tr(lang, "在当前窗口的新标签页中打开"),
        tr(lang, "在当前标签页中打开"),
    ];
    let target = owner.clone();
    let updating = Rc::new(std::cell::Cell::new(false));
    let guard = updating.clone();
    let external = tr_combo(lang, "外部文件打开方式", &labels, 0, move |index| {
        if guard.get() { return; }
        let multi = target.settings().borrow().multi_tab_enabled;
        target.settings().borrow_mut().external_file_open_mode = match index {
            0 => ExternalFileOpenMode::NewWindow,
            1 if multi => ExternalFileOpenMode::NewTab,
            _ => ExternalFileOpenMode::CurrentWindow,
        };
        commit(&target);
    });
    let target = owner.clone();
    let guard = updating.clone();
    let workspace = tr_combo(lang, "工作区文件打开方式",
        &["在新标签页中打开", "在当前标签中打开"].map(|key| tr(lang, key)), 0, move |index| {
            if guard.get() { return; }
            target.settings().borrow_mut().workspace_open_in_new_tab = index == 0;
            commit(&target);
        });
    startup.add(&external);
    startup.add(&workspace);
    // 单文档模式只提供有效目标。重建列表时不要让 GTK 的默认选项写回设置。
    let refresh = move |settings: &AppSettings| {
        updating.set(true);
        let multi = settings.multi_tab_enabled;
        let modes = ExternalFileOpenMode::OPTIONS;
        let options: Vec<_> = modes.iter().zip(&labels)
            .filter(|(mode, _)| multi || **mode != ExternalFileOpenMode::NewTab).collect();
        let names = options.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>();
        external.set_model(Some(&gtk::StringList::new(&names)));
        external.set_selected(options.iter().position(|(mode, _)| **mode == settings.external_file_open_mode).unwrap_or(0) as u32);
        workspace.set_sensitive(multi);
        workspace.set_selected(u32::from(multi && !settings.workspace_open_in_new_tab));
        updating.set(false);
    };
    refresh(settings);
    let target = owner.clone();
    startup.add(&tr_switch(lang, "启用多标签页", settings.multi_tab_enabled, move |on| {
        target.settings().borrow_mut().multi_tab_enabled = on;
        commit(&target);
        refresh(&target.settings().borrow());
    }));
    page.add(&startup);

    let save = tr_group(lang, "保存选项");
    let owner_for_save = owner.clone();
    save.add(&tr_switch(lang, "自动保存文件", settings.auto_save_enabled, move |on| {
        owner_for_save.settings().borrow_mut().auto_save_enabled = on;
        commit(&owner_for_save);
    }));
    let owner_for_switch = owner.clone();
    save.add(&tr_switch(lang, "切换文档时自动保存", settings.save_on_document_switch, move |on| {
        owner_for_switch.settings().borrow_mut().save_on_document_switch = on;
        commit(&owner_for_switch);
    }));
    let owner_for_interval = owner.clone();
    save.add(&tr_spin(lang, "快照保存间隔", f64::from(settings.snapshot_interval_seconds), 10.0, 300.0, move |seconds| {
        owner_for_interval.settings().borrow_mut().snapshot_interval_seconds = seconds;
        commit(&owner_for_interval);
    }));
    let owner_for_recovery = owner.clone();
    save.add(&tr_action(lang, "恢复未保存的文档…", move || crate::app::show_recovery_dialog(&owner_for_recovery)));
    page.add(&save);

    let format = tr_group(lang, "文本格式");
    let owner_for_encoding = owner.clone();
    format.add(&tr_combo(
        lang,
        "新建文件默认编码",
        &ENCODING_CHOICES.iter().map(|choice| (*choice).to_string()).collect::<Vec<_>>(),
        default_encoding_index(&settings.default_encoding),
        move |index| {
            owner_for_encoding.settings().borrow_mut().default_encoding = default_encoding_at(index).into();
            commit(&owner_for_encoding);
        },
    ));
    let owner_for_newline = owner.clone();
    format.add(&tr_combo(
        lang,
        "新建文件默认换行符",
        &["CRLF", "LF"].map(str::to_string),
        new_line_index(&settings.new_line_style),
        move |index| {
            owner_for_newline.settings().borrow_mut().new_line_style = new_line_at(index).into();
            commit(&owner_for_newline);
        },
    ));
    page.add(&format);

    let history = tr_group(lang, "历史记录");
    let owner_for_files = owner.clone();
    history.add(&tr_switch(lang, "记录最近文件", settings.record_recent_files, move |on| {
        owner_for_files.settings().borrow_mut().record_recent_files = on;
        commit(&owner_for_files);
    }));
    let owner_for_folders = owner.clone();
    history.add(&tr_switch(lang, "记录最近文件夹", settings.record_recent_folders, move |on| {
        owner_for_folders.settings().borrow_mut().record_recent_folders = on;
        commit(&owner_for_folders);
    }));
    let owner_for_clear = owner.clone();
    history.add(&tr_action(lang, "清除历史记录…", move || {
        let owner = owner_for_clear.clone();
        let language = owner.language();
        let owner = owner.clone();
        tr_confirm(&language, &owner.clone(), "确定要清除历史记录吗？", move || {
            let handle = owner.settings();
            let mut settings = handle.borrow_mut();
            settings.recent_files.clear();
            settings.recent_folders.clear();
            settings.last_file = None;
            settings.last_folder = None;
            drop(settings);
            commit(&owner);
            owner.set_status(&owner.tr_text("历史记录已清除"));
        });
    }));
    page.add(&history);
    page
}

fn editor_page(lang: &str, owner: &Rc<AppWindow>, settings: &AppSettings) -> adw::PreferencesPage {
    let page = tr_page(lang, "editor", "编辑器", "accessories-text-editor-symbolic");
    let document = tr_group(lang, "文档与标签");
    let owner_for_width = owner.clone();
    document.add(&tr_switch(lang, "无视最大宽度限制", settings.visual_ignore_max_width, move |on| {
        owner_for_width.settings().borrow_mut().visual_ignore_max_width = on;
        commit(&owner_for_width);
    }));
    let owner_for_handle = owner.clone();
    document.add(&tr_switch(lang, "显示段落块句柄", settings.show_paragraph_block_handle, move |on| {
        owner_for_handle.settings().borrow_mut().show_paragraph_block_handle = on;
        commit(&owner_for_handle);
    }));
    let owner_for_inline = owner.clone();
    document.add(&tr_switch(lang, "内联常见操作", settings.inline_common_actions, move |on| {
        owner_for_inline.settings().borrow_mut().inline_common_actions = on;
        commit(&owner_for_inline);
    }));
    page.add(&document);

    let visual = tr_group(lang, "可视化");
    let owner_for_visual = owner.clone();
    visual.add(&tr_action(lang, "可视化设置…", move || super::show_visual(owner_for_visual.clone())));
    page.add(&visual);

    let source = tr_group(lang, "源码模式");
    let owner_for_fonts = owner.clone();
    source.add(&tr_action(lang, "字体设置…", move || super::show_fonts(owner_for_fonts.clone())));
    let owner_for_indent = owner.clone();
    source.add(&tr_spin(lang, "默认缩进宽度", f64::from(settings.source_indent_width), 2.0, 8.0, move |width| {
        owner_for_indent.settings().borrow_mut().source_indent_width = width;
        commit(&owner_for_indent);
    }));
    page.add(&source);

    let markdown = tr_group(lang, "Markdown 行为");
    let owner_for_markdown = owner.clone();
    markdown.add(&tr_action(lang, "Markdown 行为…", move || super::show_markdown_behavior(owner_for_markdown.clone())));
    page.add(&markdown);

    let zoom = tr_group(lang, "缩放视图");
    let owner_for_restore = owner.clone();
    zoom.add(&tr_switch(lang, "打开时还原上次的缩放比例", settings.restore_zoom_on_open, move |on| {
        owner_for_restore.settings().borrow_mut().restore_zoom_on_open = on;
        commit(&owner_for_restore);
    }));
    let owner_for_wheel = owner.clone();
    zoom.add(&tr_switch(lang, "使用 Ctrl + 滚轮进行缩放", settings.ctrl_wheel_zoom, move |on| {
        owner_for_wheel.settings().borrow_mut().ctrl_wheel_zoom = on;
        commit(&owner_for_wheel);
    }));
    page.add(&zoom);
    page
}

fn appearance_page(lang: &str, owner: &Rc<AppWindow>, settings: &AppSettings) -> adw::PreferencesPage {
    let page = tr_page(lang, "appearance", "外观", "applications-graphics-symbolic");
    let catalog = crate::export::styles::global();
    let document = tr_group(lang, "文档外观");
    let styles: Vec<String> = catalog.styles.iter().map(|style| tr(lang, &style.display_name)).collect();
    let style_ids: Vec<String> = catalog.styles.iter().map(|style| style.id.clone()).collect();
    let selected_style = style_ids.iter().position(|id| id == &settings.markdown_style).unwrap_or(0) as u32;
    let owner_for_style = owner.clone();
    let style_ids = Rc::new(style_ids);
    document.add(&tr_combo(lang, "排版样式", &styles, selected_style, move |index| {
        if let Some(id) = style_ids.get(index as usize) {
            owner_for_style.settings().borrow_mut().markdown_style = id.clone();
            commit(&owner_for_style);
        }
    }));

    let themes: Vec<String> = catalog.color_themes.iter().map(|theme| tr(lang, &theme.display_name)).collect();
    let theme_ids = Rc::new(catalog.color_themes.iter().map(|theme| theme.id.clone()).collect::<Vec<_>>());
    let rendered = owner.current_theme_id();
    let selected_theme = catalog.color_themes.iter().position(|theme| Some(&theme.id) == rendered.as_ref()).unwrap_or(0) as u32;
    let owner_for_theme = owner.clone();
    let theme_row = tr_combo(lang, "颜色主题", &themes, selected_theme, move |index| {
        if owner_for_theme.settings().borrow().follow_system_theme { return; }
        if let Some(id) = theme_ids.get(index as usize) {
            let handle = owner_for_theme.settings();
            let mut settings = handle.borrow_mut();
            if settings.color_theme == *id { return; }
            settings.color_theme = id.clone();
            settings.follow_system_theme = false;
            drop(settings);
            commit(&owner_for_theme);
        }
    });
    theme_row.set_sensitive(!settings.follow_system_theme);
    document.add(&theme_row);

    let light_ids = Rc::new(catalog.color_themes.iter().filter(|theme| !theme.is_dark).map(|theme| theme.id.clone()).collect::<Vec<_>>());
    let dark_ids = Rc::new(catalog.color_themes.iter().filter(|theme| theme.is_dark).map(|theme| theme.id.clone()).collect::<Vec<_>>());
    let light_labels: Vec<String> = catalog.color_themes.iter().filter(|theme| !theme.is_dark).map(|theme| tr(lang, &theme.display_name)).collect();
    let dark_labels: Vec<String> = catalog.color_themes.iter().filter(|theme| theme.is_dark).map(|theme| tr(lang, &theme.display_name)).collect();
    let sync_rendered = {
        let theme_row = theme_row.clone();
        let owner = owner.clone();
        move || {
            if let Some(id) = owner.current_theme_id() {
                let index = crate::export::styles::global().color_themes.iter().position(|t| t.id == id);
                if let Some(index) = index {
                    theme_row.set_selected(index as u32);
                }
            }
        }
    };
    let sync_light = sync_rendered.clone();
    let sync_dark = sync_rendered.clone();
    let owner_for_light = owner.clone();
    let light = tr_combo(lang, "默认浅色主题", &light_labels, light_ids.iter().position(|id| id == &settings.default_light_theme_id).unwrap_or(0) as u32, move |index| {
        if let Some(id) = light_ids.get(index as usize) {
            owner_for_light.settings().borrow_mut().default_light_theme_id = id.clone();
            commit(&owner_for_light);
            sync_light();
        }
    });
    let owner_for_dark = owner.clone();
    let dark = tr_combo(lang, "默认深色主题", &dark_labels, dark_ids.iter().position(|id| id == &settings.default_dark_theme_id).unwrap_or(0) as u32, move |index| {
        if let Some(id) = dark_ids.get(index as usize) {
            owner_for_dark.settings().borrow_mut().default_dark_theme_id = id.clone();
            commit(&owner_for_dark);
            sync_dark();
        }
    });
    light.set_sensitive(settings.follow_system_theme);
    dark.set_sensitive(settings.follow_system_theme);
    document.add(&light);
    document.add(&dark);

    let owner_for_follow = owner.clone();
    let follow = tr_switch(lang, "与操作系统同步", settings.follow_system_theme, move |on| {
        crate::ui::theme_settings::set_follow_system(&owner_for_follow, on);
        theme_row.set_sensitive(!on);
        light.set_sensitive(on);
        dark.set_sensitive(on);
        sync_rendered();
        commit(&owner_for_follow);
    });
    document.add(&follow);
    let owner_for_highlight = owner.clone();
    document.add(&tr_switch(lang, "显示代码高亮", settings.show_code_highlight, move |on| {
        owner_for_highlight.settings().borrow_mut().show_code_highlight = on;
        commit(&owner_for_highlight);
    }));
    let owner_for_theme_settings = owner.clone();
    document.add(&tr_action(lang, "主题设置…", move || owner_for_theme_settings.show_style_settings_dialog()));
    page.add(&document);

    let window = tr_group(lang, "窗口设置");
    let owner_for_scrollbars = owner.clone();
    window.add(&tr_switch(lang, "自动隐藏滚动条", settings.auto_hide_scrollbars, move |on| {
        owner_for_scrollbars.settings().borrow_mut().auto_hide_scrollbars = on;
        commit(&owner_for_scrollbars);
    }));
    let owner_for_menu = owner.clone();
    window.add(&tr_switch(lang, "展开菜单栏", settings.menu_bar_visible, move |on| {
        owner_for_menu.settings().borrow_mut().menu_bar_visible = on;
        commit(&owner_for_menu);
    }));
    if crate::ui::topmost::supported(&gtk::prelude::WidgetExt::display(owner.gtk_window())) {
        let owner_for_top = owner.clone();
        window.add(&tr_switch(lang, "将窗口置于顶层", settings.top_most_window, move |on| {
            owner_for_top.settings().borrow_mut().top_most_window = on;
            commit(&owner_for_top);
        }));
    } else {
        // The compositor owns this state. A disabled switch would imply it is off.
        let row = adw::ActionRow::builder()
            .title(tr(lang, "将窗口置于顶层"))
            .subtitle(tr(lang, "右键单击主窗口标题栏，在系统窗口菜单中查找置顶选项。是否可用取决于桌面环境。"))
            .build();
        window.add(&row);
    }
    page.add(&window);

    let status = tr_group(lang, "状态栏");
    let owner_for_status = owner.clone();
    status.add(&tr_action(lang, "自定义状态栏…", move || owner_for_status.show_status_bar_settings_dialog()));
    page.add(&status);
    page
}

fn general_page(lang: &str, owner: &Rc<AppWindow>, settings: &AppSettings) -> adw::PreferencesPage {
    let page = tr_page(lang, "general", "通用", "preferences-system-symbolic");
    let display = tr_group(lang, "显示");
    let owner_for_language = owner.clone();
    display.add(&tr_combo(
        lang,
        "显示语言",
        &["跟随系统", "简体中文", "繁體中文", "English", "日本語"].map(|key| tr(lang, key)),
        language_index(&settings.display_language),
        move |index| {
            owner_for_language.settings().borrow_mut().display_language = language_at(index).into();
            commit(&owner_for_language);
        },
    ));
    page.add(&display);

    let updates = tr_group(lang, "软件更新");
    let flatpak = crate::data::updates::is_flatpak();
    if !flatpak {
        let owner = owner.clone();
        updates.add(&tr_switch(lang, "自动检查更新", settings.auto_check_for_updates, move |on| {
            owner.settings().borrow_mut().auto_check_for_updates = on;
            commit(&owner);
        }));
    }
    let owner_for_updates = owner.clone();
    let check = move || crate::ui::updates::check(&owner_for_updates, true);
    if flatpak {
        updates.add(&tr_action(lang, "前往 GitHub Releases", check));
    } else {
        updates.add(&tr_action(lang, "检查更新…", check));
    }
    page.add(&updates);

    let storage = tr_group(lang, "储存管理");
    storage.add(&tr_action(lang, "打开设置/缓存目录…", || open_directory(&crate::app::storage_dirs().0)));
    page.add(&storage);

    page.add(&super::logs::group(lang, owner));

    let advanced = tr_group(lang, "高级");
    let owner_for_shortcuts = owner.clone();
    advanced.add(&tr_action(lang, "快捷键…", move || crate::ui::shortcuts_window::show(owner_for_shortcuts.clone())));
    let owner_for_formatters = owner.clone();
    advanced.add(&tr_action(lang, "代码格式化器…", move || crate::ui::code_formatters::show(&owner_for_formatters)));
    let owner_for_json = owner.clone();
    advanced.add(&tr_action(lang, "配置 JSON 文件…", move || reveal_file(&crate::app::settings_path(), &owner_for_json)));
    page.add(&advanced);
    page
}

fn images_page(lang: &str, owner: &Rc<AppWindow>, settings: &AppSettings) -> adw::PreferencesPage {
    let page = tr_page(lang, "images", "图片", "image-x-generic-symbolic");
    let clipboard = tr_group(lang, "剪贴板图片");
    let owner_for_clipboard = owner.clone();
    clipboard.add(&tr_combo(
        lang,
        "处理方式",
        &["保存到默认目录", "复制到文档资源"].map(|key| tr(lang, key)),
        image_handling_index(&settings.clipboard_image_handling, true),
        move |index| {
            owner_for_clipboard.settings().borrow_mut().clipboard_image_handling = image_handling_at(index, true).into();
            commit(&owner_for_clipboard);
        },
    ));
    page.add(&clipboard);

    let files = tr_group(lang, "文件图片");
    let owner_for_file = owner.clone();
    files.add(&tr_combo(
        lang,
        "处理方式",
        &["引用原位置", "复制到文档资源"].map(|key| tr(lang, key)),
        image_handling_index(&settings.file_image_handling, false),
        move |index| {
            owner_for_file.settings().borrow_mut().file_image_handling = image_handling_at(index, false).into();
            commit(&owner_for_file);
        },
    ));
    page.add(&files);

    let directory = tr_group(lang, "默认目录");
    let owner_for_directory = owner.clone();
    directory.add(&directory_row(lang, owner, settings.image_default_directory.clone(), move |path| {
        owner_for_directory.settings().borrow_mut().image_default_directory = path.trim().to_string();
        commit(&owner_for_directory);
    }));
    let owner_for_relative = owner.clone();
    directory.add(&tr_switch(lang, "在可用时使用相对路径", settings.use_relative_paths, move |on| {
        owner_for_relative.settings().borrow_mut().use_relative_paths = on;
        commit(&owner_for_relative);
    }));
    let owner_for_dot = owner.clone();
    directory.add(&tr_switch(lang, "相对路径前加 \"./\"", settings.prefix_relative_with_dot_slash, move |on| {
        owner_for_dot.settings().borrow_mut().prefix_relative_with_dot_slash = on;
        commit(&owner_for_dot);
    }));
    page.add(&directory);
    page
}

fn open_directory(path: &std::path::Path) {
    let uri = gio::File::for_path(path).uri().to_string();
    let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
}

fn reveal_file(path: &std::path::Path, owner: &Rc<AppWindow>) {
    if path.exists() {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        launcher.open_containing_folder(Some(owner.gtk_window()), None::<&gio::Cancellable>, |_| {});
    } else if let Some(parent) = path.parent() {
        open_directory(parent);
    }
}

pub fn show(owner: Rc<AppWindow>, selected: usize) -> adw::PreferencesWindow {
    let lang = owner.language().to_string();
    let settings = owner.settings().borrow().clone();
    let window = adw::PreferencesWindow::builder()
        .title(tr(&lang, "首选项"))
        .transient_for(owner.gtk_window())
        .modal(true)
        .default_width(620)
        .default_height(650)
        .search_enabled(true)
        .build();
    let pages = [
        file_page(&lang, &owner, &settings),
        editor_page(&lang, &owner, &settings),
        appearance_page(&lang, &owner, &settings),
        general_page(&lang, &owner, &settings),
        images_page(&lang, &owner, &settings),
    ];
    let reset = adw::PreferencesGroup::new();
    reset.add(&reset_row(&lang, &owner, &window));
    pages[PreferencesPage::General.index()].add(&reset);
    for page in &pages {
        window.add(page);
    }
    let index = selected.min(PreferencesPage::ALL.len() - 1);
    owner.set_preferences_page(index);
    window.set_visible_page(&pages[index]);
    let owner_for_close = owner.clone();
    window.connect_hide(move |window| owner_for_close.preferences_closed(window));
    let owner_for_destroy = owner.clone();
    window.connect_destroy(move |window| owner_for_destroy.preferences_closed(window));
    window.present();
    window
}
