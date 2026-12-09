// 菜单模型:标题栏的主菜单(HeaderBar MenuButton)。
// 条目指向每个命令各自的动作:命令类条目是 `win.menu-<id>`(开关型写成 `win.menu-<id>(true)`,
// 动作状态为 true 时打勾),新建/打开/保存这类用 window.rs install_actions 里的专用动作。
// 可点与否落在动作的 enabled 上,由 window.rs 在每次重建模型前按 ui::menu_model 刷新。
// 按键仍走共用的 `win.command::<id>`;菜单上的快捷键提示写在条目自己的 accel 属性上。
use gtk::gio;

/// 菜单文案查表;zh-Hans 直返原文,缺键回退原文。
fn label(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 命令条目:标签 + `win.menu-<id>`(开关型带 `(true)`),加上这一刻的快捷键提示。
/// `accel` 给出命令此刻的快捷键(没有绑定的命令返回 None)。
fn command_item(menu: &gio::Menu, lang: &str, title: &str, command: &str, accel: &dyn Fn(&str) -> Option<String>) {
    let item = command_entry(&label(lang, title), command, accel);
    menu.append_item(&item);
}

/// 一个命令条目,文字已定(段落样式的标题由 l10n 给出现成的说法)。
fn command_entry(text: &str, command: &str, accel: &dyn Fn(&str) -> Option<String>) -> gio::MenuItem {
    with_shortcut(gio::MenuItem::new(Some(text), Some(&detailed_action(command))), accel(command))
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

/// 一个菜单命令在模型里的写法。开关型命令带 target:`true` 的意思不是「点下去变成 true」,
/// 而是「动作状态等于 true 时打勾」(按下之后由命令自己翻转)。
fn detailed_action(command: &str) -> String {
    if super::menu_model::is_toggle(command) {
        format!("win.menu-{command}(true)")
    } else {
        format!("win.menu-{command}")
    }
}

fn section(parent: &gio::Menu) -> gio::Menu {
    let section = gio::Menu::new();
    parent.append_section(None, &section);
    section
}

/// 主菜单:文件/编辑/插入/格式/视图/帮助(对齐桌面七组结构)。
/// recent:最近文件与文件夹条目(按 settings 顺序;菜单层分「最近文件」「最近文件夹」两组渲染)。
/// `accel`:命令此刻的快捷键(默认表经用户自定义覆盖之后的),只用在条目的提示上。
pub fn main_menu_model(
    lang: &str,
    recent_files: &[(String, String)],
    recent_folders: &[(String, String)],
    workspace_open: bool,
    accel: &dyn Fn(&str) -> Option<String>,
) -> gio::Menu {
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
    if recent_files.is_empty() && recent_folders.is_empty() {
        recent_menu
            .append(Some(&label(lang, "没有最近项目")), Some("win.disabled-placeholder"));
    } else {
        if !recent_files.is_empty() {
            let files_section = gio::Menu::new();
            files_section.append(Some(&label(lang, "最近文件")), Some("win.disabled-placeholder"));
            for (index, (name, _)) in recent_files.iter().enumerate() {
                files_section.append(
                    Some(&format!("{}  {}", index + 1, name)),
                    Some(&format!("win.openRecent::{index}")),
                );
            }
            recent_menu.append_section(None, &files_section);
        }
        if !recent_folders.is_empty() {
            let folders_section = gio::Menu::new();
            folders_section.append(Some(&label(lang, "最近文件夹")), Some("win.disabled-placeholder"));
            for (index, (name, _)) in recent_folders.iter().enumerate() {
                folders_section.append(
                    Some(&format!("{}  {}", index + 1, name)),
                    Some(&format!("win.openRecentFolder::{index}")),
                );
            }
            recent_menu.append_section(None, &folders_section);
        }
    }
    file.append_submenu(Some(&label(lang, "最近项目")), &recent_menu);
    command_item(&file, lang, "恢复未保存的文件…", "recoverUnsavedFiles", accel);

    let file_save = section(&file);
    dedicated_item(&file_save, lang, "保存", "save", "save", accel);
    command_item(&file_save, lang, "保存全部", "saveAll", accel);
    dedicated_item(&file_save, lang, "另存为…", "saveAs", "saveAs", accel);

    let file_export = section(&file);
    // 「导出…」打开导出窗口(PDF / HTML / 长图),对齐 macOS;不再按格式分菜单项。
    dedicated_item(&file_export, lang, "导出…", "export", "export", accel);
    dedicated_item(&file_export, lang, "打印…", "print", "print", accel);

    let file_workspace = section(&file);
    let has_workspace = workspace_open;
    command_item(&file_workspace, lang, "在工作区定位", "revealActiveTabInWorkspace", accel);
    command_item(&file_workspace, lang, "复制文件路径", "copyActiveTabPath", accel);
    command_item(&file_workspace, lang, "复制文件内容", "copyActiveFileContents", accel);
    command_item(&file_workspace, lang, "重命名", "renameActiveTab", accel);
    file_workspace.append(Some(&label(lang, "分享")), Some("win.share"));

    let file_close = section(&file);
    command_item(&file_close, lang, "关闭当前标签页", "closeCurrentTab", accel);
    if has_workspace {
        command_item(&file_close, lang, "关闭文件夹", "closeFolder", accel);
    }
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
    edit_clip.append_submenu(Some(&label(lang, "复制为")), &copy_as);
    command_item(&edit_clip, lang, "粘贴", "paste", accel);
    command_item(&edit_clip, lang, "粘贴为纯文本", "pastePlainText", accel);
    let edit_find = section(&edit);
    dedicated_item(&edit_find, lang, "查找与替换", "find", "find", accel);
    command_item(&edit_find, lang, "全选", "selectAll", accel);
    menu.append_submenu(Some(&label(lang, "编辑")), &edit);

    // ---- 插入 ----
    let insert = gio::Menu::new();
    command_item(&insert, lang, "插入表格", "insertTable", accel);
    command_item(&insert, lang, "水平线", "insertHorizontalRule", accel);
    command_item(&insert, lang, "插入 Mermaid 图表", "insertMermaid", accel);
    command_item(&insert, lang, "插入脚注…", "insertFootnote", accel);
    let insert_math = section(&insert);
    command_item(&insert_math, lang, "行内公式", "insertMathInline", accel);
    command_item(&insert_math, lang, "块级公式", "insertMathBlock", accel);
    let insert_meta = section(&insert);
    command_item(&insert_meta, lang, "YAML 前置元数据", "showFrontMatter", accel);
    menu.append_submenu(Some(&label(lang, "插入")), &insert);

    // ---- 格式 ----
    let format = gio::Menu::new();
    command_item(&format, lang, "加粗", "toggleBold", accel);
    command_item(&format, lang, "斜体", "toggleItalic", accel);
    command_item(&format, lang, "下划线", "toggleUnderline", accel);
    command_item(&format, lang, "删除线", "toggleStrike", accel);
    command_item(&format, lang, "高亮", "toggleHighlight", accel);
    command_item(&format, lang, "行内代码", "toggleCode", accel);
    let format_paragraph = section(&format);
    let paragraph_style = gio::Menu::new();
    command_item(&paragraph_style, lang, "正文", "setParagraph", accel);
    // 标题级别与 macOS 的 levelName 一致:「一级标题」/「Heading 1」。
    for level in 1..=6u8 {
        let title = crate::l10n::heading_label(lang, level);
        paragraph_style.append_item(&command_entry(&title, &format!("setHeading{level}"), accel));
    }
    format_paragraph.append_submenu(Some(&label(lang, "段落样式")), &paragraph_style);
    let lists = gio::Menu::new();
    command_item(&lists, lang, "无序列表", "toggleBulletList", accel);
    command_item(&lists, lang, "有序列表", "toggleOrderedList", accel);
    command_item(&lists, lang, "任务列表", "toggleTaskList", accel);
    format_paragraph.append_submenu(Some(&label(lang, "列表")), &lists);
    command_item(&format_paragraph, lang, "引用", "toggleBlockquote", accel);
    command_item(&format_paragraph, lang, "代码块", "toggleCodeBlock", accel);
    let alerts = gio::Menu::new();
    command_item(&alerts, lang, "备注", "insertAlertNote", accel);
    command_item(&alerts, lang, "提示", "insertAlertTip", accel);
    command_item(&alerts, lang, "重要", "insertAlertImportant", accel);
    command_item(&alerts, lang, "注意", "insertAlertCaution", accel);
    command_item(&alerts, lang, "警告", "insertAlertWarning", accel);
    format_paragraph.append_submenu(Some(&label(lang, "提示框")), &alerts);
    let format_ops = section(&format);
    command_item(&format_ops, lang, "段前插入行", "insertLineBefore", accel);
    command_item(&format_ops, lang, "段后插入行", "insertLineAfter", accel);
    command_item(&format_ops, lang, "清除格式", "clearFormat", accel);
    menu.append_submenu(Some(&label(lang, "格式")), &format);

    // ---- 视图 ----
    let view = gio::Menu::new();
    command_item(&view, lang, "源码模式", "sourceMode", accel);
    command_item(&view, lang, "显示侧栏", "toggleSidebar", accel);
    command_item(&view, lang, "只读模式", "toggleReadOnlyMode", accel);
    let view_zoom = section(&view);
    command_item(&view_zoom, lang, "放大", "zoomIn", accel);
    command_item(&view_zoom, lang, "缩小", "zoomOut", accel);
    command_item(&view_zoom, lang, "重置为100%", "resetZoom", accel);
    let view_prefs = section(&view);
    view_prefs.append(Some(&label(lang, "偏好设置…")), Some("win.showPreferences"));
    menu.append_submenu(Some(&label(lang, "视图")), &view);

    // ---- 帮助 ----
    let help = gio::Menu::new();
    help.append(Some(&label(lang, "关于 MarkLeaf")), Some("win.showAbout"));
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

/// 模型里用到的菜单命令(`win.menu-<id>` 里的 id),按出现顺序,去重。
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
            if let Some(submenu) = model.item_link(index, "submenu") {
                walk(&submenu, out);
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

    /// 菜单里一个叶子条目:路径(「 › » 连起来)、完整动作、快捷键提示(没有绑定的是 None)。
    struct Entry {
        path: String,
        action: String,
        accel: Option<String>,
    }

    /// 菜单里每个叶子条目。标签、动作、快捷键都是条目的属性:带参数的动作在模型里拆成
    /// `action` 与 `target` 两个属性(target 是字符串就是 `copyHtml`,是布尔就是开关型的 `true`),
    /// 这里按 GIO 的 detailed action 写法拼回去(`win.menu-copyHtml`、`win.menu-toggleBold(true)`)。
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
                    // target 的类型随命令而定(字符串参数,或开关型的布尔),所以按变体取。
                    let detailed = match menu
                        .item_attribute_value(index, "target", None)
                        .map(|value| value.print(true).to_string())
                    {
                        Some(target) => format!("{action}({target})"),
                        None => action,
                    };
                    out.push(Entry { path, action: detailed, accel: attribute(index, "accel") });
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
        let menu = main_menu_model(lang, &[], &[], false, &|_| None);
        entries(menu.upcast_ref::<gio::MenuModel>(), "", &mut out);
        out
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
    fn menu_labels_follow_the_interface_language() {
        let english = main_entries("en-US");
        assert!(english.iter().any(|(path, _)| path.ends_with(" › Copy As › HTML")), "英文菜单里应有 Copy As:{english:?}");
        let japanese = main_entries("ja-JP");
        assert!(japanese.iter().any(|(path, _)| path.ends_with(" › コピー形式 › HTML")), "日文菜单里应有 コピー形式:{japanese:?}");
    }

    /// 菜单里所有条目的动作(不含最近项目与占位这类带序号参数、或按环境出现的条目)。
    fn all_actions() -> Vec<String> {
        let menu = main_menu_model(
            "zh-Hans",
            &[("a.md".into(), "/tmp/a.md".into())],
            &[("docs".into(), "/tmp/docs".into())],
            true,
            &|_| None,
        );
        let mut found = Vec::new();
        entries(menu.upcast_ref::<gio::MenuModel>(), "", &mut found);
        found.into_iter().map(|(_, action)| action).collect()
    }

    /// 按一张快捷键表建出的菜单里,每个条目的快捷键提示。
    fn shown_accels(table: &crate::ui::shortcuts::ShortcutTable) -> Vec<(String, Option<String>)> {
        let menu = main_menu_model("zh-Hans", &[], &[], false, &|command| table.accel_for(command));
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
        assert_eq!(accel_of(&table, "格式 › 段落样式 › 一级标题").as_deref(), Some("<Control>1"));
        // 专用动作的条目(保存、另存为、打开、查找这些另建了 win.save 等动作的命令)同理:
        // 它们的按键也登记在 `win.command::<id>` 上,条目所指的动作名下没有加速键可查。
        for (path, expected) in [
            ("文件 › 新建 › Markdown 文件", "<Control>n"),
            ("文件 › 打开…", "<Control>o"),
            ("文件 › 保存", "<Control>s"),
            ("文件 › 另存为…", "<Control><Shift>S"),
            ("文件 › 导出…", "<Control><Shift>e"),
            ("文件 › 打印…", "<Control>p"),
            ("编辑 › 查找与替换", "<Control>f"),
        ] {
            assert_eq!(accel_of(&table, path).as_deref(), Some(expected), "{path} 旁应显示 {expected}");
        }
        // 没有绑定快捷键的命令不带提示。
        assert_eq!(accel_of(&table, "编辑 › 复制为 › HTML"), None);
        assert_eq!(accel_of(&table, "文件 › 分享"), None);
        // 自定义过的快捷键:提示跟着变(菜单每次弹出都重建)。清除之后不再显示。
        let mut settings = crate::data::settings::AppSettings::default();
        settings.shortcuts.insert("copy".to_string(), "<Control><Alt>c".to_string());
        settings.shortcuts.insert("save".to_string(), "<Control><Alt>w".to_string());
        let customized = crate::app::shortcuts(&settings);
        assert_eq!(accel_of(&customized, "编辑 › 拷贝").as_deref(), Some("<Control><Alt>c"));
        assert_eq!(accel_of(&customized, "文件 › 保存").as_deref(), Some("<Control><Alt>w"));
        let mut cleared = crate::ui::shortcuts::default_table();
        cleared.clear_accel("copy");
        assert_eq!(accel_of(&cleared, "编辑 › 拷贝"), None);
    }

    #[test]
    fn toggle_entries_carry_a_target() {
        // 有状态的动作必须带 target:不带 target 的条目 GTK 既不勾选也不可点
        // (在 GTK 4.22 上实测)。开关型命令都经 detailed_action 写出 `(true)`。
        // 菜单里出现的开关型条目都必须写成 `win.menu-<id>(true)`。
        let actions = all_actions();
        for action in &actions {
            let Some(command) = action.strip_prefix("win.menu-").and_then(|rest| rest.strip_suffix("(true)")) else {
                continue;
            };
            assert!(crate::ui::menu_model::is_toggle(command), "{action} 带了 target,但 {command} 不在开关表里");
        }
        for command in ["toggleBold", "toggleItalic", "setParagraph", "setHeading1", "toggleSidebar", "toggleReadOnlyMode", "sourceMode"] {
            let expected = format!("win.menu-{command}(true)");
            assert!(actions.contains(&expected), "菜单里 {command} 应写成 {expected}");
        }
        // 开关表里的命令不会不带 target 地出现在菜单上(那样的条目点了没反应)。
        for command in crate::ui::menu_model::TOGGLE_COMMANDS {
            let bare = format!("win.menu-{command}");
            assert!(!actions.contains(&bare), "开关型命令 {command} 的条目缺 target:{bare}");
        }
        // 非开关型命令不带 target。
        for command in ["copyPlain", "copyHtml", "undo", "insertTable", "closeCurrentTab", "renameActiveTab", "zoomIn"] {
            let expected = format!("win.menu-{command}");
            assert!(all_actions().contains(&expected), "菜单里 {command} 应写成 {expected}");
        }
    }

    #[test]
    fn every_command_action_is_refreshed() {
        // 每个条目要么是 `win.menu-<id>`(由 window.rs 的 refresh_menu_actions 刷新),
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
            "win.share",
            "win.find",
            "win.showPreferences",
            "win.showAbout",
            // 「最近文件」「最近文件夹」分组标题的占位:GIO 菜单项必须指向动作才显示文本。
            "win.disabled-placeholder",
            // 最近项目:按 settings 的顺序生成,参数是序号。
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
                    || matches!(crate::bridge::command_router::route(command), crate::bridge::command_router::CommandRoute::Host(_));
                assert!(known, "菜单里的 {command} 既不是宿主命令,也不在内核表里");
            } else {
                assert!(dedicated.contains(&name), "菜单里的 {name} 不是已知的专用动作");
            }
        }
    }
}
