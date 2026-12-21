// 菜单模型:标题栏的主菜单(HeaderBar MenuButton)。
// 条目指向每个命令各自的动作:命令类条目是 `win.menu-<id>`(开关型是有状态的动作,状态为 true 时
// 打勾),新建/打开/保存这类用 window.rs install_actions 里的专用动作,子菜单的父项是
// `win.menu-<x>Parent`(只管可不可点)。可点与否落在动作的 enabled 上,由 window.rs 在每次重建
// 模型前按 ui::menu_model 刷新。
// 按键仍走共用的 `win.command::<id>`;菜单上的快捷键提示写在条目自己的 accel 属性上。
use gtk::gio;

/// 菜单文案查表;zh-Hans 直返原文,缺键回退原文。
fn label(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 命令条目:标签 + `win.menu-<id>`,加上这一刻的快捷键提示。
/// `accel` 给出命令此刻的快捷键(没有绑定的命令返回 None)。
fn command_item(menu: &gio::Menu, lang: &str, title: &str, command: &str, accel: &dyn Fn(&str) -> Option<String>) {
    let item = command_entry(&label(lang, title), command, accel);
    menu.append_item(&item);
}

/// 一个命令条目,文字已定(段落样式的标题由 l10n 给出现成的说法,图片的缩放比例是数字)。
fn command_entry(text: &str, command: &str, accel: &dyn Fn(&str) -> Option<String>) -> gio::MenuItem {
    with_shortcut(gio::MenuItem::new(Some(text), Some(&format!("win.menu-{command}"))), accel(command))
}

/// 子菜单的父项。macOS 上父项随组内的代表命令置灰(没有文档、光标不在表格里……);GTK 的条目
/// 可不可点只看它所指的动作,父项没有动作时恒可点,所以父项指向一个只管可点的动作
/// `win.menu-<parent>`(规则见 ui::menu_model::SUBMENU_PARENTS)。点它只是展开子菜单。
fn submenu(parent: &gio::Menu, lang: &str, title: &str, parent_command: &str, content: &gio::Menu) {
    append_submenu(parent, &label(lang, title), parent_command, content);
}

fn append_submenu(parent: &gio::Menu, title: &str, parent_command: &str, content: &gio::Menu) {
    let item = gio::MenuItem::new(Some(title), Some(&format!("win.menu-{parent_command}")));
    item.set_submenu(Some(content));
    parent.append_item(&item);
}

/// 专用动作的条目:新建、打开、保存这类命令在 window.rs install_actions 里另建了动作
/// (`win.save` 等),条目指的就是它。按键仍登记在 `win.command::<command>` 上,条目所指的
/// 动作名下没有加速键可查,所以提示同样写在条目上,取 `command` 此刻的绑定。
fn dedicated_item(menu: &gio::Menu, lang: &str, title: &str, action: &str, command: &str, accel: &dyn Fn(&str) -> Option<String>) {
    let item = gio::MenuItem::new(Some(&label(lang, title)), Some(&format!("win.{action}")));
    menu.append_item(&with_shortcut(item, accel(command)));
}

/// 把快捷键提示写到条目上。
///
/// GTK 取条目旁的提示时先看条目自己的 accel 属性,没有才去查条目所指动作的加速键;菜单里的
/// 条目指向各自的 `win.menu-<id>` 或专用动作,那里不挂加速键(按键由 `win.command::<id>` 处理),
/// 所以提示要写在条目上。菜单每次弹出重建,自定义过的快捷键随之更新。
fn with_shortcut(item: gio::MenuItem, accel: Option<String>) -> gio::MenuItem {
    if let Some(accel) = accel {
        item.set_attribute_value("accel", Some(&gtk::glib::Variant::from(accel.as_str())));
    }
    item
}

fn recent_item(menu: &gio::Menu, action: &str, number: usize, name: &str, path: &str) {
    // 菜单显示期间其他窗口可能调整最近项目的顺序，目标必须跟随原条目。
    let label = format!("{number}  {}", name.replace('_', "__"));
    let item = gio::MenuItem::new(Some(&label), None);
    item.set_action_and_target_value(Some(action), Some(&gtk::glib::Variant::from(path)));
    menu.append_item(&item);
}

fn section(parent: &gio::Menu) -> gio::Menu {
    let section = gio::Menu::new();
    parent.append_section(None, &section);
    section
}

/// 主菜单:文件/编辑/插入/格式/视图/帮助。
/// recent:最近文件与文件夹条目(按 settings 顺序;菜单层分「最近文件」「最近文件夹」两组渲染)。
/// `accel`:命令此刻的快捷键(默认表经用户自定义覆盖之后的),只用在条目的提示上。
pub fn main_menu_model(
    lang: &str,
    recent_files: Option<&[(String, String)]>,
    recent_folders: Option<&[(String, String)]>,
    accel: &dyn Fn(&str) -> Option<String>,
) -> gio::Menu {
    main_menu_model_with_state(None, lang, recent_files, recent_folders, accel)
}

pub fn main_menu_model_with_state(
    kernel: Option<&crate::bridge::command_state::CommandState>,
    lang: &str,
    recent_files: Option<&[(String, String)]>,
    recent_folders: Option<&[(String, String)]>,
    accel: &dyn Fn(&str) -> Option<String>,
) -> gio::Menu {
    // GTK does not draw toggle indicators on submenu rows. Keep the native
    // submenu action and arrow, and mark only the three style groups.
    let style_group = |parent: &gio::Menu, title: String, command: &str, children: &gio::Menu| {
        let text = if super::menu_model::parent_checked(command, kernel) {
            format!("✓  {title}")
        } else {
            title
        };
        append_submenu(parent, &text, command, children);
    };
    let menu = gio::Menu::new();

    // ---- 文件(对齐 macOS fileMenu / Windows BuildFileMenu) ----
    let file = gio::Menu::new();
    let new_doc = gio::Menu::new();
    dedicated_item(&new_doc, lang, "Markdown 文件", "newMarkdown", "new", accel);
    dedicated_item(&new_doc, lang, "文本文件", "newPlainText", "newPlainText", accel);
    file.append_submenu(Some(&label(lang, "新建")), &new_doc);
    command_item(&file, lang, "新建窗口", "newWindow", accel);
    dedicated_item(&file, lang, "打开…", "open", "open", accel);
    command_item(&file, lang, "以只读方式打开…", "openReadOnly", accel);
    command_item(&file, lang, "在新窗口中打开…", "openInNewWindow", accel);
    dedicated_item(&file, lang, "打开文件夹…", "openFolder", "openFolder", accel);

    // 最近项目:文件组 + 文件夹组(常显;空态显示占位文本,对齐桌面)。
    let recent_menu = gio::Menu::new();
    let placeholder = Some("win.disabled-placeholder");
    if recent_files.is_none() && recent_folders.is_none() {
        recent_menu.append(Some(&label(lang, "(未启用记录)")), placeholder);
    }
    let groups = [
        (recent_files, label(lang, "最近文件"), "win.openRecent"),
        (recent_folders, label(lang, "最近文件夹"), "win.openRecentFolder"),
    ];
    for (items, heading, action) in &groups {
        let Some(items) = items else { continue };
        let group = section(&recent_menu);
        group.append(Some(heading), placeholder);
        if items.is_empty() {
            group.append(Some(&label(lang, "(暂无)")), placeholder);
        }
        for (index, (name, path)) in items.iter().enumerate() {
            let key = name.to_lowercase();
            let duplicate = groups.iter().filter_map(|g| g.0).flatten()
                .filter(|(other, _)| other.to_lowercase() == key).nth(1).is_some();
            let parent = std::path::Path::new(path).parent().and_then(|p| p.file_name());
            let title = match parent {
                Some(parent) if duplicate => format!("{name} — {}", parent.to_string_lossy()),
                _ => name.clone(),
            };
            recent_item(&group, action, index + 1, &title, path);
        }
    }
    let file_recent = section(&file);
    file_recent.append_submenu(Some(&label(lang, "最近项目")), &recent_menu);
    command_item(&file_recent, lang, "恢复未保存的文件", "recoverUnsavedFiles", accel);

    let file_save = section(&file);
    dedicated_item(&file_save, lang, "保存", "save", "save", accel);
    command_item(&file_save, lang, "保存全部", "saveAll", accel);
    dedicated_item(&file_save, lang, "另存为…", "saveAs", "saveAs", accel);

    let file_export = section(&file);
    // 「导出…」打开导出窗口(PDF / HTML / 长图),对齐 macOS;不再按格式分菜单项。
    dedicated_item(&file_export, lang, "导出…", "export", "export", accel);
    dedicated_item(&file_export, lang, "打印…", "print", "print", accel);

    let file_workspace = section(&file);
    command_item(&file_workspace, lang, "在工作区定位", "revealActiveTabInWorkspace", accel);
    command_item(&file_workspace, lang, "复制文件路径", "copyActiveTabPath", accel);
    command_item(&file_workspace, lang, "复制文件内容", "copyActiveFileContents", accel);
    // 「在 Finder 中显示」在 Linux 上是文件管理器;命令 id 沿用 macOS 的。
    command_item(&file_workspace, lang, "在文件管理器中显示", "revealActiveTabInFinder", accel);
    command_item(&file_workspace, lang, "重命名…", "renameActiveTab", accel);

    command_item(&section(&file), lang, "首选项…", "showPreferences", accel);

    let file_close = section(&file);
    command_item(&file_close, lang, "关闭当前标签页", "closeCurrentTab", accel);
    command_item(&file_close, lang, "关闭文件夹", "closeFolder", accel);
    let quit = with_shortcut(gio::MenuItem::new(Some(&label(lang, "退出")), Some("app.quit")), accel("quit"));
    file_close.append_item(&quit);
    menu.append_submenu(Some(&label(lang, "文件")), &file);

    // ---- 编辑 ----
    let edit = gio::Menu::new();
    command_item(&edit, lang, "撤销", "undo", accel);
    command_item(&edit, lang, "重做", "redo", accel);
    let edit_clip = section(&edit);
    command_item(&edit_clip, lang, "剪切", "cut", accel);
    command_item(&edit_clip, lang, "拷贝", "copy", accel);
    // 「复制为 › 纯文本 / Markdown / HTML」:对齐 macOS 的同名子菜单。HTML 那一项把选区的
    // HTML 源码作为纯文本复制(Windows 的「复制 HTML 源码」)。
    let copy_as = gio::Menu::new();
    command_item(&copy_as, lang, "纯文本", "copyPlain", accel);
    command_item(&copy_as, lang, "Markdown", "copyMarkdown", accel);
    command_item(&copy_as, lang, "HTML", "copyHtml", accel);
    submenu(&edit_clip, lang, "复制为", "copyAsParent", &copy_as);
    command_item(&edit_clip, lang, "粘贴", "paste", accel);
    command_item(&edit_clip, lang, "粘贴为纯文本", "pastePlainText", accel);
    let edit_find = section(&edit);
    command_item(&edit_find, lang, "查找与替换", "find", accel);
    command_item(&edit_find, lang, "全选", "selectAll", accel);
    menu.append_submenu(Some(&label(lang, "编辑")), &edit);

    // ---- 插入(对齐 macOS insertMenu) ----
    let insert = gio::Menu::new();
    let insert_image = gio::Menu::new();
    command_item(&insert_image, lang, "插入本地图片…", "insertImage", accel);
    command_item(&insert_image, lang, "插入来自互联网的图片…", "insertImageFromUrl", accel);
    submenu(&insert, lang, "图片", "insertImageParent", &insert_image);
    command_item(&insert, lang, "插入表格", "insertTable", accel);
    command_item(&insert, lang, "插入 Mermaid 图表", "insertMermaid", accel);
    command_item(&insert, lang, "插入超链接…", "insertLink", accel);
    command_item(&insert, lang, "插入脚注…", "insertFootnote", accel);
    let insert_math = section(&insert);
    command_item(&insert_math, lang, "行内公式", "insertMathInline", accel);
    command_item(&insert_math, lang, "块级公式", "insertMathBlock", accel);
    command_item(&insert_math, lang, "水平线", "insertHorizontalRule", accel);
    let insert_meta = section(&insert);
    command_item(&insert_meta, lang, "YAML 前置元数据", "showFrontMatter", accel);
    menu.append_submenu(Some(&label(lang, "插入")), &insert);

    // ---- 格式(对齐 macOS formatMenu;表格里的「调整列宽」取自 Windows) ----
    let format = gio::Menu::new();
    command_item(&format, lang, "加粗", "toggleBold", accel);
    command_item(&format, lang, "斜体", "toggleItalic", accel);
    command_item(&format, lang, "下划线", "toggleUnderline", accel);
    command_item(&format, lang, "删除线", "toggleStrike", accel);
    command_item(&format, lang, "高亮", "toggleHighlight", accel);
    command_item(&format, lang, "行内代码", "toggleCode", accel);
    let format_paragraph = section(&format);
    // 段落样式:正文、标题(各级)、提升与降低标题级别。
    let paragraph_style = gio::Menu::new();
    command_item(&paragraph_style, lang, "正文", "setParagraph", accel);
    let headings = gio::Menu::new();
    // 标题级别与 macOS 的 levelName 一致:「一级标题」/「Heading 1」。
    for level in 1..=6u8 {
        headings.append_item(&command_entry(&crate::l10n::heading_label(lang, level), &format!("setHeading{level}"), accel));
    }
    style_group(&paragraph_style, label(lang, "标题"), "headingParent", &headings);
    let heading_level = section(&paragraph_style);
    command_item(&heading_level, lang, "提升标题级别", "promoteHeading", accel);
    command_item(&heading_level, lang, "降低标题级别", "demoteHeading", accel);
    style_group(&format_paragraph, label(lang, "段落样式"), "paragraphStyleParent", &paragraph_style);
    let lists = gio::Menu::new();
    command_item(&lists, lang, "无序列表", "toggleBulletList", accel);
    command_item(&lists, lang, "有序列表", "toggleOrderedList", accel);
    command_item(&lists, lang, "任务列表", "toggleTaskList", accel);
    let list_indent = section(&lists);
    command_item(&list_indent, lang, "增加列表缩进", "indentListItem", accel);
    command_item(&list_indent, lang, "减少列表缩进", "outdentListItem", accel);
    style_group(&format_paragraph, label(lang, "列表"), "listParent", &lists);
    command_item(&format_paragraph, lang, "引用", "toggleBlockquote", accel);
    command_item(&format_paragraph, lang, "代码块", "toggleCodeBlock", accel);
    let alerts = gio::Menu::new();
    command_item(&alerts, lang, "备注", "insertAlertNote", accel);
    command_item(&alerts, lang, "提示", "insertAlertTip", accel);
    command_item(&alerts, lang, "重要", "insertAlertImportant", accel);
    command_item(&alerts, lang, "警告", "insertAlertWarning", accel);
    command_item(&alerts, lang, "注意", "insertAlertCaution", accel);
    submenu(&format_paragraph, lang, "提示框", "alertParent", &alerts);
    let format_objects = section(&format);
    let paragraph_actions = gio::Menu::new();
    command_item(&paragraph_actions, lang, "段前插入行", "insertLineBefore", accel);
    command_item(&paragraph_actions, lang, "段后插入行", "insertLineAfter", accel);
    let paragraph_edit = section(&paragraph_actions);
    command_item(&paragraph_edit, lang, "重复该段", "duplicateParagraph", accel);
    command_item(&paragraph_edit, lang, "删除该段", "deleteParagraph", accel);
    submenu(&format_objects, lang, "段落操作", "paragraphActionsParent", &paragraph_actions);
    let table = gio::Menu::new();
    // 表格与图片两组的条目名与 macOS 主菜单相同:右键菜单同款的键(在上方添加行、删除当前行……)
    // 两端都有译文;「编辑表格标题… / 编辑图片标题…」带省略号(会打开对话框),与右键菜单的
    // 对话框标题区分开。
    command_item(&table, lang, "编辑表格标题…", "editTableCaption", accel);
    command_item(&table, lang, "在上方添加行", "addRowBefore", accel);
    command_item(&table, lang, "在下方添加行", "addRowAfter", accel);
    command_item(&table, lang, "删除当前行", "deleteRow", accel);
    command_item(&table, lang, "在左侧添加列", "addColumnBefore", accel);
    command_item(&table, lang, "在右侧添加列", "addColumnAfter", accel);
    command_item(&table, lang, "删除当前列", "deleteColumn", accel);
    command_item(&table, lang, "左对齐", "alignTableLeft", accel);
    command_item(&table, lang, "居中对齐", "alignTableCenter", accel);
    command_item(&table, lang, "右对齐", "alignTableRight", accel);
    // 「调整列宽」是 Windows 有而 macOS 没有的(两端取并集)。
    let table_widths = gio::Menu::new();
    command_item(&table_widths, lang, "根据内容调整列宽", "fitTableContents", accel);
    command_item(&table_widths, lang, "平均分配列宽", "distributeTableColumns", accel);
    command_item(&table_widths, lang, "恢复自动列宽", "resetTableWidths", accel);
    submenu(&table, lang, "调整列宽", "tableWidthsParent", &table_widths);
    command_item(&table, lang, "删除表格", "deleteTable", accel);
    submenu(&format_objects, lang, "表格", "tableParent", &table);
    let image = gio::Menu::new();
    command_item(&image, lang, "更换图片…", "changeImage", accel);
    command_item(&image, lang, "编辑图片标题…", "editImageCaption", accel);
    for (percent, command) in [(50, "resizeImage50"), (75, "resizeImage75"), (90, "resizeImage90"), (100, "resizeImage100")] {
        image.append_item(&command_entry(&format!("{percent}%"), command, accel));
    }
    command_item(&image, lang, "顺时针旋转图片", "rotateImage", accel);
    command_item(&image, lang, "将图片另存为…", "saveImageAs", accel);
    submenu(&format_objects, lang, "图片", "imageParent", &image);
    let format_tools = section(&format);
    command_item(&format_tools, lang, "格式刷", "formatPainter", accel);
    command_item(&format_tools, lang, "应用格式刷", "formatPainterApply", accel);
    command_item(&format_tools, lang, "格式化代码块", "formatCodeBlock", accel);
    let format_clear = section(&format);
    command_item(&format_clear, lang, "清除格式", "clearFormat", accel);
    menu.append_submenu(Some(&label(lang, "格式")), &format);

    // ---- 视图(对齐 macOS viewMenu;从上到下同一分组、同一次序) ----
    let view = gio::Menu::new();
    command_item(&view, lang, "显示侧栏", "toggleSidebar", accel);
    let sidebar_settings = gio::Menu::new();
    command_item(&sidebar_settings, lang, "工作区", "workspaceTab", accel);
    command_item(&sidebar_settings, lang, "大纲", "outlineTab", accel);
    command_item(&sidebar_settings, lang, "树结构", "treeView", accel);
    command_item(&sidebar_settings, lang, "文档列表", "listView", accel);
    command_item(&sidebar_settings, lang, "在右侧显示大纲", "toggleDetachedOutline", accel);
    submenu(&view, lang, "侧栏设置", "sidebarSettingsParent", &sidebar_settings);
    command_item(&view, lang, "显示状态栏", "toggleStatusBar", accel);
    // 「展开菜单栏」是 Linux 自己的一项(两端的视图菜单里都没有):主菜单可以显示成菜单栏
    // (标题栏中间一排顶层菜单),取代右端的汉堡按钮。照 GNOME 应用的惯例写成开关。
    command_item(&view, lang, "展开菜单栏", "toggleMenuBar", accel);
    // 「标签页管理」:逐标签的列表在标签栏的「所有标签」按钮里(与 macOS 的溢出按钮同一个
    // 位置),主菜单里不重复。
    let tab_management = gio::Menu::new();
    command_item(&tab_management, lang, "上一个标签", "tabPrevious", accel);
    command_item(&tab_management, lang, "下一个标签", "tabNext", accel);
    command_item(&tab_management, lang, "关闭当前标签页", "closeCurrentTab", accel);
    command_item(&tab_management, lang, "关闭其他标签", "closeOtherTabs", accel);
    command_item(&tab_management, lang, "重新打开关闭的标签", "restoreClosedTab", accel);
    submenu(&view, lang, "标签页管理", "tabManagementParent", &tab_management);

    let view_mode = section(&view);
    command_item(&view_mode, lang, "源码模式", "sourceMode", accel);
    command_item(&view_mode, lang, "只读模式", "toggleReadOnlyMode", accel);

    let view_focus = section(&view);
    command_item(&view_focus, lang, "段落专注模式", "toggleEditorFocusMode", accel);
    command_item(&view_focus, lang, "打字机模式", "toggleTypewriterMode", accel);
    command_item(&view_focus, lang, "最简模式", "toggleFocusMode", accel);
    command_item(&view_focus, lang, "全屏幕模式", "toggleFullScreen", accel);

    let view_zoom = section(&view);
    // 「设置缩放」:百分比列表,活动标签的缩放是哪一档哪一档打勾。
    let zoom_menu = gio::Menu::new();
    for percent in crate::ui::menu_policy::ZOOM_OPTIONS {
        zoom_menu.append_item(&command_entry(&format!("{percent}%"), &format!("setZoom{percent}"), accel));
    }
    submenu(&view_zoom, lang, "设置缩放", "zoomParent", &zoom_menu);
    command_item(&view_zoom, lang, "放大", "zoomIn", accel);
    command_item(&view_zoom, lang, "缩小", "zoomOut", accel);
    command_item(&view_zoom, lang, "重置为100%", "resetZoom", accel);

    let view_appearance = section(&view);
    command_item(&view_appearance, lang, "主题设置…", "showThemeSettings", accel);

    let view_tools = section(&view);
    command_item(&view_tools, lang, "重新渲染所有 Mermaid 图表", "rerenderAllMermaid", accel);
    // 重启编辑器:重新载入页面并把当前内容放回去,未保存的修改不丢(与 macOS 同一分组)。
    command_item(&view_tools, lang, "重启编辑器", "restartEditor", accel);

    menu.append_submenu(Some(&label(lang, "视图")), &view);

    // ---- 帮助 ----
    let help = gio::Menu::new();
    command_item(&help, lang, "欢迎", "openWelcome", accel);
    let samples = gio::Menu::new();
    for (title, sample) in crate::data::help_documents::SAMPLES {
        command_item(&samples, lang, title, sample.command, accel);
    }
    help.append_submenu(Some(&label(lang, "示例文档")), &samples);
    let help_links = section(&help);
    command_item(&help_links, lang, "快捷键", "showShortcuts", accel);
    command_item(&help_links, lang, "更新内容", "openChangelog", accel);
    command_item(&help_links, lang, "学习 Markdown…", "learnMarkdown", accel);
    command_item(&help_links, lang, "在线帮助", "openHelp", accel);
    let help_tools = section(&help);
    command_item(&help_tools, lang, "管理可选字体…", "installOptionalFonts", accel);
    command_item(&help_tools, lang, "代码格式化器…", "codeFormatterManager", accel);
    command_item(&section(&help), lang, "检查更新…", "checkForUpdates", accel);
    command_item(&section(&help), lang, "关于 MarkLeaf", "showAbout", accel);
    menu.append_submenu(Some(&label(lang, "帮助")), &help);

    menu
}

/// 上下文菜单:按桌面规范精简的命令集(参数动作 win.ctx-command)。
pub fn context_menu_model(lang: &str) -> gio::Menu {
    let menu = gio::Menu::new();
    for (key, command) in [
        ("剪切", "cut"),
        ("拷贝", "copy"),
        ("粘贴", "paste"),
        ("撤销", "undo"),
        ("重做", "redo"),
        ("加粗", "toggleBold"),
        ("斜体", "toggleItalic"),
        ("插入表格", "insertTable"),
        ("清除格式", "clearFormat"),
        ("声明代码语言…", "setCodeBlockLanguage"),
    ] {
        menu.append(Some(&label(lang, key)), Some(&format!("win.ctx-command::{command}")));
    }
    menu
}

/// 模型里用到的菜单命令(`win.menu-<id>` 里的 id,含子菜单的父项),按出现顺序,去重。
/// 窗口在把模型交给浮层之前,要为其中每个命令登记动作:条目指向的动作不存在时,GTK 不显示该条目。
pub fn model_commands(model: &gio::MenuModel) -> Vec<String> {
    // 遍历菜单模型要 gio 的扩展 trait(MenuModelExt)。
    use gtk::gio::prelude::*;

    fn walk(model: &gio::MenuModel, out: &mut Vec<String>) {
        for index in 0..model.n_items() {
            // 分段(append_section)是一个带 `section` 链接的条目,进去递归。
            if let Some(section) = model.item_link(index, "section") {
                walk(&section, out);
                continue;
            }
            let action = model
                .item_attribute_value(index, "action", None)
                .and_then(|value| value.get::<String>())
                .unwrap_or_default();
            if let Some(command) = action.strip_prefix("win.menu-") {
                if !out.iter().any(|seen| seen == command) {
                    out.push(command.to_string());
                }
            }
            // 子菜单的父项自己也有动作(只管可点),与它里面的条目一起登记。
            if let Some(submenu) = model.item_link(index, "submenu") {
                walk(&submenu, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(model, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    // 遍历菜单模型要 gio 的扩展 trait(MenuModelExt);整个 prelude 带进来。
    use gtk::gio::prelude::*;

    /// 菜单里一个叶子条目:路径(「 › 」连起来)、动作、快捷键提示(没有绑定的是 None)。
    struct Entry {
        path: String,
        action: String,
        accel: Option<String>,
    }

    /// 菜单里每个叶子条目:标签、动作、快捷键都是条目的属性(菜单里的条目都不带 target)。
    ///
    /// 分段(append_section)在模型里是一个没有标签的条目,带一个 `section` 链接;它的条目在
    /// 界面上与上一段同级显示,所以进到分段里递归时路径前缀不变。有子菜单的条目往下递归。
    fn walk_entries(menu: &gio::MenuModel, prefix: &str, out: &mut Vec<Entry>) {
        let attribute = |index: i32, name: &str| {
            menu.item_attribute_value(index, name, None).and_then(|value| value.get::<String>())
        };
        for index in 0..menu.n_items() {
            if let Some(section) = menu.item_link(index, "section") {
                walk_entries(&section, prefix, out);
                continue;
            }
            let Some(label) = attribute(index, "label").filter(|label| !label.is_empty()) else {
                // 没有标签的条目(占位、分隔线)不算条目。
                continue;
            };
            let path = if prefix.is_empty() { label } else { format!("{prefix} › {label}") };
            match menu.item_link(index, "submenu") {
                Some(submenu) => walk_entries(&submenu, &path, out),
                None => {
                    let action = attribute(index, "action").unwrap_or_default();
                    out.push(Entry { path, action, accel: attribute(index, "accel") });
                }
            }
        }
    }

    /// 菜单里每个条目的标签与完整动作。
    fn entries(menu: &gio::MenuModel, prefix: &str, out: &mut Vec<(String, String)>) {
        let mut found = Vec::new();
        walk_entries(menu, prefix, &mut found);
        out.extend(found.into_iter().map(|entry| (entry.path, entry.action)));
    }

    fn main_entries(lang: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let menu = main_menu_model(lang, Some(&[]), Some(&[]), &|_| None);
        entries(menu.upcast_ref::<gio::MenuModel>(), "", &mut out);
        out
    }

    #[test]
    fn recent_sections_distinguish_empty_disabled_and_duplicate_names() {
        let files = [("Note.md".into(), "/project_a/Note.md".into())];
        let folders = [("note.md".into(), "/project_b/note.md".into())];
        let labels = |files: Option<&[(String, String)]>, folders: Option<&[(String, String)]>| {
            let menu = main_menu_model("zh-Hans", files, folders, &|_| None);
            let mut out = Vec::new();
            entries(menu.upcast_ref(), "", &mut out);
            out.into_iter().filter_map(|(path, _)| path.strip_prefix("文件 › 最近项目 › ").map(str::to_owned)).collect::<Vec<_>>()
        };
        assert_eq!(labels(None, None), ["(未启用记录)"]);
        assert_eq!(labels(Some(&files), None), ["最近文件", "1  Note.md"]);
        assert_eq!(labels(None, Some(&[])), ["最近文件夹", "(暂无)"]);
        assert_eq!(labels(Some(&files), Some(&folders)), ["最近文件", "1  Note.md — project__a", "最近文件夹", "1  note.md — project__b"]);
    }

    #[test]
    fn recent_items_keep_the_path_even_with_punctuation_and_mnemonics() {
        let menu = gio::Menu::new();
        let path = "/tmp/a_b/会议 '文档' (1).md";
        recent_item(&menu, "win.openRecent", 1, "a_b.md", path);
        let get = |key| menu.item_attribute_value(0, key, None).unwrap().get::<String>().unwrap();
        assert_eq!(get("target"), path);
        assert_eq!(get("action"), "win.openRecent");
        assert_eq!(get("label"), "1  a__b.md");
    }

    #[test]
    fn help_offers_starting_documents_and_desktop_sample_order() {
        let entries = main_entries("zh-Hans");
        let samples: Vec<_> = entries.iter()
            .filter(|(path, _)| path.starts_with("帮助 › 示例文档 › "))
            .map(|(_, action)| action.as_str())
            .collect();
        assert_eq!(samples, [
            "win.menu-openSampleMarkdownBasics", "win.menu-openSampleListsAndTasks",
            "win.menu-openSampleTables", "win.menu-openSampleImages",
            "win.menu-openSampleFootnotesAndLinks", "win.menu-openSampleAlert",
            "win.menu-openSampleCodeBlocks", "win.menu-openSampleMathFormulas",
            "win.menu-openSampleMermaidDiagrams", "win.menu-openSampleYamlBasic",
            "win.menu-openSampleYamlAdvanced", "win.menu-openSampleTypography",
        ]);
        for title in ["欢迎", "快捷键", "更新内容", "学习 Markdown…", "在线帮助", "管理可选字体…", "代码格式化器…", "检查更新…", "关于 MarkLeaf"] {
            assert!(entries.iter().any(|(path, _)| path == &format!("帮助 › {title}")), "{title}");
        }
    }

    #[test]
    fn copy_as_offers_plain_text_markdown_and_html() {
        // 对齐 macOS 的「复制为 › 纯文本 / Markdown / HTML」;HTML 那一项把 HTML 源码作为纯文本复制。
        let all = main_entries("zh-Hans");
        let listed: Vec<(&str, &str)> = all
            .iter()
            .filter(|(path, _)| path.starts_with("编辑 › 复制为 › "))
            .map(|(path, action)| (path.rsplit(" › ").next().unwrap_or_default(), action.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("纯文本", "win.menu-copyPlain"),
                ("Markdown", "win.menu-copyMarkdown"),
                ("HTML", "win.menu-copyHtml"),
            ]
        );
    }

    #[test]
    fn the_three_copy_as_commands_are_host_commands() {
        // 它们都要先把选区交给内核导出、再由宿主写系统剪贴板,所以必须由宿主处理。
        for command in ["copyPlain", "copyMarkdown", "copyHtml"] {
            assert!(
                matches!(crate::bridge::command_router::route(command), crate::bridge::command_router::CommandRoute::Host(_)),
                "{command} 应由宿主处理"
            );
        }
    }

    #[test]
    fn the_file_menu_has_no_export_selection_entry() {
        // 两端都没有「把选区导出成 HTML 文件」这个功能:文件菜单里不留点了没反应的条目。
        let all = main_entries("en-US");
        assert!(
            !all.iter().any(|(_, action)| action.contains("exportSelection")),
            "文件菜单里不该再有 exportSelection:{all:?}"
        );
        // 「导出…」与「打印…」仍在。
        for kept in ["win.export", "win.print"] {
            assert!(all.iter().any(|(_, action)| action == kept), "文件菜单里应有 {kept}");
        }
    }

    #[test]
    fn the_file_menu_reveals_the_document_in_the_file_manager() {
        // macOS 的「文件」菜单在「复制文件内容」与「重命名」之间有「在 Finder 中显示」。Linux 上
        // 是文件管理器,说法是 Linux 专有的;命令 id 沿用 macOS 的。
        let english = main_entries("en-US");
        let position = |title: &str| {
            english.iter().position(|(path, _)| path == title).unwrap_or_else(|| panic!("文件菜单里应有 {title}:{english:?}"))
        };
        assert!(!english.iter().any(|(_, action)| action == "win.share"));
        let reveal = position("File › Reveal in File Manager");
        assert!(position("File › Copy File Contents") < reveal && reveal < position("File › Rename…"), "{english:?}");
        assert!(english[reveal].1.ends_with("revealActiveTabInFinder"), "{:?}", english[reveal]);
    }

    #[test]
    fn menu_labels_follow_the_interface_language() {
        let english = main_entries("en-US");
        assert!(english.iter().any(|(path, _)| path.ends_with(" › Copy As › HTML")), "英文菜单里应有 Copy As:{english:?}");
        let japanese = main_entries("ja-JP");
        assert!(japanese.iter().any(|(path, _)| path.ends_with(" › コピー形式 › HTML")), "日文菜单里应有 コピー形式:{japanese:?}");
    }

    /// 菜单里所有条目的动作(不含最近项目与占位这类带路径参数、或按环境出现的条目)。
    fn all_actions() -> Vec<String> {
        let menu = main_menu_model(
            "zh-Hans",
            Some(&[("a.md".into(), "/tmp/a.md".into())]),
            Some(&[("docs".into(), "/tmp/docs".into())]),
            &|_| None,
        );
        let mut found = Vec::new();
        entries(menu.upcast_ref::<gio::MenuModel>(), "", &mut found);
        found.into_iter().map(|(_, action)| action).collect()
    }

    /// 按一张快捷键表建出的菜单里,每个条目的快捷键提示。
    fn shown_accels(table: &crate::ui::shortcuts::ShortcutTable) -> Vec<(String, Option<String>)> {
        let menu = main_menu_model("zh-Hans", Some(&[]), Some(&[]), &|command| table.accel_for(command));
        let mut found = Vec::new();
        walk_entries(menu.upcast_ref::<gio::MenuModel>(), "", &mut found);
        found.into_iter().map(|entry| (entry.path, entry.accel)).collect()
    }

    #[test]
    fn command_items_show_their_shortcut() {
        // 条目指向各自的 `win.menu-<id>` 动作,那里不挂加速键(按键由 `win.command::<id>` 处理)。
        // GTK 取提示时先看条目自己的 accel 属性,没有才去查动作的加速键——提示不写在条目上,
        // 菜单里的按键提示就没了。
        let accel_of = |table: &crate::ui::shortcuts::ShortcutTable, path: &str| {
            shown_accels(table).into_iter().find(|(item, _)| item == path).and_then(|(_, accel)| accel)
        };
        let table = crate::ui::shortcuts::default_table();
        assert_eq!(accel_of(&table, "编辑 › 拷贝").as_deref(), Some("<Control>c"));
        assert_eq!(accel_of(&table, "格式 › 加粗").as_deref(), Some("<Control>b"));
        // 段落样式的标题走的是另一条建条目的路,提示同样要有。
        assert_eq!(accel_of(&table, "格式 › 段落样式 › 标题 › 一级标题").as_deref(), Some("<Control>1"));
        // 补进菜单的条目照样带提示;没有绑定的不带。
        for (path, expected) in [
            ("插入 › 插入超链接…", "<Control>k"),
            ("格式 › 段落样式 › 提升标题级别", "<Control><Alt>period"),
            ("格式 › 列表 › 增加列表缩进", "<Control>bracketright"),
            ("格式 › 格式刷", "<Control><Shift>c"),
        ] {
            assert_eq!(accel_of(&table, path).as_deref(), Some(expected), "{path} 旁应显示 {expected}");
        }
        assert_eq!(accel_of(&table, "格式 › 表格 › 删除当前行"), None);
        assert_eq!(accel_of(&table, "格式 › 图片 › 50%"), None);
        // 标签页管理里的条目照样带提示。
        assert_eq!(accel_of(&table, "视图 › 标签页管理 › 下一个标签").as_deref(), Some("<Control>Tab"));
        assert_eq!(accel_of(&table, "视图 › 标签页管理 › 上一个标签").as_deref(), Some("<Control><Shift>Tab"));
        assert_eq!(accel_of(&table, "视图 › 标签页管理 › 关闭当前标签页").as_deref(), Some("<Control>w"));
        assert_eq!(accel_of(&table, "视图 › 标签页管理 › 关闭其他标签").as_deref(), Some("<Control><Alt>w"));
        assert_eq!(accel_of(&table, "视图 › 标签页管理 › 重新打开关闭的标签").as_deref(), Some("<Control><Shift>T"));
        // 专用动作的条目(保存、另存为、打开、查找这些另建了 win.save 等动作的命令)同理:
        // 它们的按键也登记在 `win.command::<id>` 上,条目所指的动作名下没有加速键可查。
        for (path, expected) in [
            ("文件 › 新建 › Markdown 文件", "<Control>n"),
            ("文件 › 打开…", "<Control>o"),
            ("文件 › 保存", "<Control>s"),
            ("文件 › 另存为…", "<Control><Shift>S"),
            ("文件 › 导出…", "<Control><Shift>e"),
            ("文件 › 打印…", "<Control>p"),
            ("文件 › 关闭文件夹", "<Control><Alt>q"),
            ("文件 › 退出", "<Control>q"),
            ("编辑 › 查找与替换", "<Control>f"),
        ] {
            assert_eq!(accel_of(&table, path).as_deref(), Some(expected), "{path} 旁应显示 {expected}");
        }
        // 没有绑定快捷键的命令不带提示。
        assert_eq!(accel_of(&table, "编辑 › 复制为 › HTML"), None);
        // 自定义过的快捷键:提示跟着变(菜单每次弹出都重建)。清除之后不再显示。
        let mut settings = crate::data::settings::AppSettings::default();
        settings.shortcuts.insert("copy".to_string(), "<Control><Alt>c".to_string());
        // 换一个默认表里没人用的键:默认表会变,别在这里复用某个命令的默认键。
        settings.shortcuts.insert("save".to_string(), "<Control><Alt>e".to_string());
        let customized = crate::app::shortcuts(&settings);
        assert_eq!(accel_of(&customized, "编辑 › 拷贝").as_deref(), Some("<Control><Alt>c"));
        assert_eq!(accel_of(&customized, "文件 › 保存").as_deref(), Some("<Control><Alt>e"));
        let mut cleared = crate::ui::shortcuts::default_table();
        cleared.clear_accel("copy");
        assert_eq!(accel_of(&cleared, "编辑 › 拷贝"), None);
    }

    #[test]
    fn toggle_entries_point_at_their_own_action_without_a_target() {
        // 开关型条目写成不带 target 的 `win.menu-<id>`,动作是不带参数的有状态动作:GTK 据此把它画成
        // 「勾」。带 target 的画成单选点,不带 target 而动作带参数的既不可点也不勾
        // (在 GTK 4.14 与 4.22 上实测)。菜单里的条目一律不带 target。
        let mut found = Vec::new();
        let menu = main_menu_model("zh-Hans", Some(&[]), Some(&[]), &|_| None);
        walk_entries(menu.upcast_ref::<gio::MenuModel>(), "", &mut found);
        for entry in &found {
            assert!(!entry.action.contains('('), "{} 的条目带了 target:{}", entry.path, entry.action);
        }
        for command in [
            "toggleBold", "toggleItalic", "setParagraph", "insertLink", "alignTableLeft", "formatPainter", "toggleSidebar", "toggleReadOnlyMode",
            "sourceMode",
        ] {
            let expected = format!("win.menu-{command}");
            assert!(found.iter().any(|entry| entry.action == expected), "菜单里应有 {expected}");
        }
        // 非开关型命令同样指向自己的动作。
        for command in ["copyPlain", "copyHtml", "undo", "insertTable", "closeCurrentTab", "renameActiveTab", "zoomIn"] {
            let expected = format!("win.menu-{command}");
            assert!(found.iter().any(|entry| entry.action == expected), "菜单里应有 {expected}");
        }
    }

    /// 菜单里每个带子菜单的条目:(标题, 动作)。
    fn submenu_titles(lang: &str) -> Vec<(String, String)> {
        use gtk::gio::prelude::*;
        let menu = main_menu_model(lang, Some(&[]), Some(&[]), &|_| None);
        let mut out = Vec::new();
        fn walk(menu: &gio::MenuModel, out: &mut Vec<(String, String)>) {
            for index in 0..menu.n_items() {
                if let Some(section) = menu.item_link(index, "section") {
                    walk(&section, out);
                    continue;
                }
                if let Some(submenu) = menu.item_link(index, "submenu") {
                    let label = menu.item_attribute_value(index, "label", None).and_then(|value| value.get::<String>()).unwrap_or_default();
                    let action = menu.item_attribute_value(index, "action", None).and_then(|value| value.get::<String>()).unwrap_or_default();
                    out.push((label, action));
                    walk(&submenu, out);
                }
            }
        }
        walk(menu.upcast_ref::<gio::MenuModel>(), &mut out);
        out
    }

    #[test]
    fn repeated_submenu_titles_are_only_the_two_image_groups() {
        // GTK 的翻页式菜单浮层(PopoverMenu 的 SLIDING 形态)拿条目标题当子菜单的页名,同名的子菜单
        // 撞在同一页上:点「插入 › 图片」打开的是「格式 › 图片」那一页。主菜单因此用逐层弹出的
        // NESTED 形态(见 ui::window::rebuild_main_menu),同名无妨——两端(macOS、Windows)都是这
        // 两个都叫「图片」的子菜单。这里记下重名的只有这一对:再添一对的话要记得形态仍得是嵌套的。
        for lang in ["zh-Hans", "en-US", "zh-Hant", "ja-JP"] {
            let titles = submenu_titles(lang);
            let mut repeated: Vec<&String> = Vec::new();
            for (index, (title, _)) in titles.iter().enumerate() {
                let earlier = titles[..index].iter().any(|(seen, _)| seen == title);
                if earlier && !repeated.contains(&title) {
                    repeated.push(title);
                }
            }
            assert_eq!(repeated, Vec::<&String>::from([&titles.iter().find(|(_, action)| action == "win.menu-imageParent").expect("格式 › 图片").0]),
                "{lang} 的菜单里出现了新的同名子菜单");
            assert!(titles.iter().any(|(_, action)| action == "win.menu-insertImageParent"), "{lang} 的菜单里应有「插入 › 图片」");
        }
    }

    /// 菜单里某个子菜单下的条目,按出现顺序:(完整路径, 动作)。
    fn listed_under(prefix: &str) -> Vec<(String, String)> {
        main_entries("zh-Hans").into_iter().filter(|(path, _)| path.starts_with(&format!("{prefix} › "))).collect()
    }

    fn menu_groups(index: i32) -> Vec<Vec<String>> {
        let menu = main_menu_model("zh-Hans", None, None, &|_| None);
        let submenu = menu.item_link(index, "submenu").unwrap();
        let mut groups = vec![Vec::new()];
        let title = |m: &gio::MenuModel, i| m.item_attribute_value(i, "label", None).unwrap().get::<String>().unwrap();
        for i in 0..submenu.n_items() {
            if let Some(group) = submenu.item_link(i, "section") {
                groups.push((0..group.n_items()).map(|j| title(&group, j)).collect());
            } else {
                groups[0].push(title(&submenu, i));
            }
        }
        groups
    }

    #[test]
    fn help_menu_groups_match_windows() {
        assert_eq!(menu_groups(5), [
            vec!["欢迎", "示例文档"],
            vec!["快捷键", "更新内容", "学习 Markdown…", "在线帮助"],
            vec!["管理可选字体…", "代码格式化器…"],
            vec!["检查更新…"],
            vec!["关于 MarkLeaf"],
        ]);
    }

    #[test]
    fn file_menu_groups_match_windows() {
        assert_eq!(menu_groups(0), [
            vec!["新建", "新建窗口", "打开…", "以只读方式打开…", "在新窗口中打开…", "打开文件夹…"],
            vec!["最近项目", "恢复未保存的文件"],
            vec!["保存", "保存全部", "另存为…"],
            vec!["导出…", "打印…"],
            vec!["在工作区定位", "复制文件路径", "复制文件内容", "在文件管理器中显示", "重命名…"],
            vec!["首选项…"],
            vec!["关闭当前标签页", "关闭文件夹", "退出"],
        ]);
    }

    #[test]
    fn desktop_dialog_entries_use_registered_menu_commands() {
        let entries = main_entries("zh-Hans");
        for (path, command) in [
            ("文件 › 首选项…", "showPreferences"),
            ("编辑 › 查找与替换", "find"),
            ("帮助 › 关于 MarkLeaf", "showAbout"),
        ] {
            assert!(entries.contains(&(path.to_string(), format!("win.menu-{command}"))), "{path}");
        }
    }

    #[test]
    fn insert_menu_matches_the_desktop_tree() {
        // 对齐 macOS insertMenu(与 Windows BuildInsertMenu 同一分组)。
        let found = listed_under("插入");
        let listed: Vec<(&str, &str)> = found.iter().map(|(path, action)| (path.as_str(), action.as_str())).collect();
        assert_eq!(
            listed,
            [
                ("插入 › 图片 › 插入本地图片…", "win.menu-insertImage"),
                ("插入 › 图片 › 插入来自互联网的图片…", "win.menu-insertImageFromUrl"),
                ("插入 › 插入表格", "win.menu-insertTable"),
                ("插入 › 插入 Mermaid 图表", "win.menu-insertMermaid"),
                ("插入 › 插入超链接…", "win.menu-insertLink"),
                ("插入 › 插入脚注…", "win.menu-insertFootnote"),
                ("插入 › 行内公式", "win.menu-insertMathInline"),
                ("插入 › 块级公式", "win.menu-insertMathBlock"),
                ("插入 › 水平线", "win.menu-insertHorizontalRule"),
                ("插入 › YAML 前置元数据", "win.menu-showFrontMatter"),
            ]
        );
    }

    #[test]
    fn format_menu_matches_the_desktop_tree() {
        // 对齐 macOS formatMenu;表格里的「调整列宽」是 Windows 有而 macOS 没有的(两端取并集)。
        let found = listed_under("格式");
        let listed: Vec<(&str, &str)> = found.iter().map(|(path, action)| (path.as_str(), action.as_str())).collect();
        assert_eq!(
            listed,
            [
                ("格式 › 加粗", "win.menu-toggleBold"),
                ("格式 › 斜体", "win.menu-toggleItalic"),
                ("格式 › 下划线", "win.menu-toggleUnderline"),
                ("格式 › 删除线", "win.menu-toggleStrike"),
                ("格式 › 高亮", "win.menu-toggleHighlight"),
                ("格式 › 行内代码", "win.menu-toggleCode"),
                ("格式 › 段落样式 › 正文", "win.menu-setParagraph"),
                ("格式 › 段落样式 › 标题 › 一级标题", "win.menu-setHeading1"),
                ("格式 › 段落样式 › 标题 › 二级标题", "win.menu-setHeading2"),
                ("格式 › 段落样式 › 标题 › 三级标题", "win.menu-setHeading3"),
                ("格式 › 段落样式 › 标题 › 四级标题", "win.menu-setHeading4"),
                ("格式 › 段落样式 › 标题 › 五级标题", "win.menu-setHeading5"),
                ("格式 › 段落样式 › 标题 › 六级标题", "win.menu-setHeading6"),
                ("格式 › 段落样式 › 提升标题级别", "win.menu-promoteHeading"),
                ("格式 › 段落样式 › 降低标题级别", "win.menu-demoteHeading"),
                ("格式 › 列表 › 无序列表", "win.menu-toggleBulletList"),
                ("格式 › 列表 › 有序列表", "win.menu-toggleOrderedList"),
                ("格式 › 列表 › 任务列表", "win.menu-toggleTaskList"),
                ("格式 › 列表 › 增加列表缩进", "win.menu-indentListItem"),
                ("格式 › 列表 › 减少列表缩进", "win.menu-outdentListItem"),
                ("格式 › 引用", "win.menu-toggleBlockquote"),
                ("格式 › 代码块", "win.menu-toggleCodeBlock"),
                ("格式 › 提示框 › 备注", "win.menu-insertAlertNote"),
                ("格式 › 提示框 › 提示", "win.menu-insertAlertTip"),
                ("格式 › 提示框 › 重要", "win.menu-insertAlertImportant"),
                ("格式 › 提示框 › 警告", "win.menu-insertAlertWarning"),
                ("格式 › 提示框 › 注意", "win.menu-insertAlertCaution"),
                ("格式 › 段落操作 › 段前插入行", "win.menu-insertLineBefore"),
                ("格式 › 段落操作 › 段后插入行", "win.menu-insertLineAfter"),
                ("格式 › 段落操作 › 重复该段", "win.menu-duplicateParagraph"),
                ("格式 › 段落操作 › 删除该段", "win.menu-deleteParagraph"),
                ("格式 › 表格 › 编辑表格标题…", "win.menu-editTableCaption"),
                ("格式 › 表格 › 在上方添加行", "win.menu-addRowBefore"),
                ("格式 › 表格 › 在下方添加行", "win.menu-addRowAfter"),
                ("格式 › 表格 › 删除当前行", "win.menu-deleteRow"),
                ("格式 › 表格 › 在左侧添加列", "win.menu-addColumnBefore"),
                ("格式 › 表格 › 在右侧添加列", "win.menu-addColumnAfter"),
                ("格式 › 表格 › 删除当前列", "win.menu-deleteColumn"),
                ("格式 › 表格 › 左对齐", "win.menu-alignTableLeft"),
                ("格式 › 表格 › 居中对齐", "win.menu-alignTableCenter"),
                ("格式 › 表格 › 右对齐", "win.menu-alignTableRight"),
                ("格式 › 表格 › 调整列宽 › 根据内容调整列宽", "win.menu-fitTableContents"),
                ("格式 › 表格 › 调整列宽 › 平均分配列宽", "win.menu-distributeTableColumns"),
                ("格式 › 表格 › 调整列宽 › 恢复自动列宽", "win.menu-resetTableWidths"),
                ("格式 › 表格 › 删除表格", "win.menu-deleteTable"),
                ("格式 › 图片 › 更换图片…", "win.menu-changeImage"),
                ("格式 › 图片 › 编辑图片标题…", "win.menu-editImageCaption"),
                ("格式 › 图片 › 50%", "win.menu-resizeImage50"),
                ("格式 › 图片 › 75%", "win.menu-resizeImage75"),
                ("格式 › 图片 › 90%", "win.menu-resizeImage90"),
                ("格式 › 图片 › 100%", "win.menu-resizeImage100"),
                ("格式 › 图片 › 顺时针旋转图片", "win.menu-rotateImage"),
                ("格式 › 图片 › 将图片另存为…", "win.menu-saveImageAs"),
                ("格式 › 格式刷", "win.menu-formatPainter"),
                ("格式 › 应用格式刷", "win.menu-formatPainterApply"),
                ("格式 › 格式化代码块", "win.menu-formatCodeBlock"),
                ("格式 › 清除格式", "win.menu-clearFormat"),
            ]
        );
    }

    #[test]
    fn view_menu_matches_the_desktop_tree() {
        // 对齐 macOS viewMenu 的分组与次序。没做的两项不在此列:「显示代码高亮」「与操作系统同步」
        // 要等设置下发给内核。
        let found = listed_under("视图");
        let listed: Vec<(&str, &str)> = found.iter().map(|(path, action)| (path.as_str(), action.as_str())).collect();
        assert_eq!(
            listed,
            [
                ("视图 › 显示侧栏", "win.menu-toggleSidebar"),
                ("视图 › 侧栏设置 › 工作区", "win.menu-workspaceTab"),
                ("视图 › 侧栏设置 › 大纲", "win.menu-outlineTab"),
                ("视图 › 侧栏设置 › 树结构", "win.menu-treeView"),
                ("视图 › 侧栏设置 › 文档列表", "win.menu-listView"),
                ("视图 › 侧栏设置 › 在右侧显示大纲", "win.menu-toggleDetachedOutline"),
                ("视图 › 显示状态栏", "win.menu-toggleStatusBar"),
                ("视图 › 展开菜单栏", "win.menu-toggleMenuBar"),
                ("视图 › 标签页管理 › 上一个标签", "win.menu-tabPrevious"),
                ("视图 › 标签页管理 › 下一个标签", "win.menu-tabNext"),
                ("视图 › 标签页管理 › 关闭当前标签页", "win.menu-closeCurrentTab"),
                ("视图 › 标签页管理 › 关闭其他标签", "win.menu-closeOtherTabs"),
                ("视图 › 标签页管理 › 重新打开关闭的标签", "win.menu-restoreClosedTab"),
                ("视图 › 源码模式", "win.menu-sourceMode"),
                ("视图 › 只读模式", "win.menu-toggleReadOnlyMode"),
                ("视图 › 段落专注模式", "win.menu-toggleEditorFocusMode"),
                ("视图 › 打字机模式", "win.menu-toggleTypewriterMode"),
                ("视图 › 最简模式", "win.menu-toggleFocusMode"),
                ("视图 › 全屏幕模式", "win.menu-toggleFullScreen"),
                ("视图 › 设置缩放 › 50%", "win.menu-setZoom50"),
                ("视图 › 设置缩放 › 75%", "win.menu-setZoom75"),
                ("视图 › 设置缩放 › 90%", "win.menu-setZoom90"),
                ("视图 › 设置缩放 › 100%", "win.menu-setZoom100"),
                ("视图 › 设置缩放 › 110%", "win.menu-setZoom110"),
                ("视图 › 设置缩放 › 125%", "win.menu-setZoom125"),
                ("视图 › 设置缩放 › 150%", "win.menu-setZoom150"),
                ("视图 › 设置缩放 › 175%", "win.menu-setZoom175"),
                ("视图 › 设置缩放 › 200%", "win.menu-setZoom200"),
                ("视图 › 放大", "win.menu-zoomIn"),
                ("视图 › 缩小", "win.menu-zoomOut"),
                ("视图 › 重置为100%", "win.menu-resetZoom"),
                ("视图 › 主题设置…", "win.menu-showThemeSettings"),
                ("视图 › 重新渲染所有 Mermaid 图表", "win.menu-rerenderAllMermaid"),
                ("视图 › 重启编辑器", "win.menu-restartEditor"),
            ]
        );
    }

    #[test]
    fn tab_management_menu_matches_the_desktop_tree() {
        // 对齐 macOS「视图 › 标签页管理」:上一个 / 下一个标签、关闭当前标签页、关闭其他标签、
        // 重新打开关闭的标签。逐标签的列表在标签栏的「所有标签」按钮里,不在这里。
        let found = listed_under("视图 › 标签页管理");
        let listed: Vec<(&str, &str)> = found.iter().map(|(path, action)| (path.as_str(), action.as_str())).collect();
        assert_eq!(
            listed,
            [
                ("视图 › 标签页管理 › 上一个标签", "win.menu-tabPrevious"),
                ("视图 › 标签页管理 › 下一个标签", "win.menu-tabNext"),
                ("视图 › 标签页管理 › 关闭当前标签页", "win.menu-closeCurrentTab"),
                ("视图 › 标签页管理 › 关闭其他标签", "win.menu-closeOtherTabs"),
                ("视图 › 标签页管理 › 重新打开关闭的标签", "win.menu-restoreClosedTab"),
            ]
        );
    }

    #[test]
    fn submenu_parents_are_registered_with_their_items() {
        // 父项的动作 `win.menu-<x>Parent` 与子项一起登记:条目指向的动作不存在时,GTK 不显示该条目。
        let menu = main_menu_model("zh-Hans", Some(&[]), Some(&[]), &|_| None);
        let commands = model_commands(menu.upcast_ref::<gio::MenuModel>());
        let parents = crate::ui::menu_model::SUBMENU_PARENTS
            .iter()
            .map(|(parent, _)| *parent)
            .chain(crate::ui::menu_model::RULED_SUBMENU_PARENTS.iter().copied());
        for parent in parents {
            assert!(commands.iter().any(|command| command == parent), "子菜单父项 {parent} 没有登记动作");
        }
    }

    #[test]
    fn every_command_action_is_refreshed() {
        // 每个条目要么是 `win.menu-<id>`(含子菜单的父项;由 window.rs 的 refresh_menu_actions 刷新),
        // 要么是 install_actions 里的专用动作(同一处刷新)。不在这两类的条目会一直可点。
        let dedicated = [
            "win.newMarkdown",
            "win.newPlainText",
            "win.open",
            "win.openFolder",
            "win.save",
            "win.saveAs",
            "win.export",
            "win.print",
            "app.quit",
            // 「最近文件」「最近文件夹」分组标题的占位:GIO 菜单项必须指向动作才显示文本。
            "win.disabled-placeholder",
            // 最近项目:按 settings 的顺序生成,参数是路径。
            "win.openRecent",
            "win.openRecentFolder",
        ];
        for action in all_actions() {
            let name = action.split('(').next().unwrap_or_default();
            if let Some(command) = name.strip_prefix("win.menu-") {
                // 命令 id 要么在宿主路由表里,要么是内核表里的动作:两边都不认识的 id 没有可用性规则。
                let kernel = crate::bridge::command_state::CommandState::new(Some(
                    &serde_json::from_str(include_str!("../../tests/fixtures/command_state/paragraph.json"))
                        .expect("夹具是合法 JSON"),
                ));
                let known = kernel.has_action(command)
                    || matches!(crate::bridge::command_router::route(command), crate::bridge::command_router::CommandRoute::Host(_))
                    || crate::ui::menu_model::is_submenu_parent(command);
                assert!(known, "菜单里的 {command} 既不是宿主命令,不在内核表里,也不是子菜单父项");
            } else {
                assert!(dedicated.contains(&name), "菜单里的 {name} 不是已知的专用动作");
            }
        }
    }
}
