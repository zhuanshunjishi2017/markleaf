// 菜单模型:主菜单(HeaderBar MenuButton)与上下文菜单。
// 菜单项全部指向 win. 动作(见 window.rs install_actions);纯内核命令走
// 统一的 win.command::<id>(command_router 按桌面路由表分派)。
use gtk::gio;

/// 菜单文案查表;zh-Hans 直返原文,缺键回退原文。
fn label(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 内核命令条目(对齐 macOS NativeMenuBuilder 的内核透传集)。
fn command_item(menu: &gio::Menu, lang: &str, title: &str, command: &str) {
    menu.append(Some(&label(lang, title)), Some(&format!("win.command::{command}")));
}

fn section(parent: &gio::Menu) -> gio::Menu {
    let section = gio::Menu::new();
    parent.append_section(None, &section);
    section
}

/// 主菜单:文件/编辑/插入/格式/视图/帮助(对齐桌面七组结构)。
/// recent:最近文件与文件夹条目(按 settings 顺序;菜单层分「最近文件」「最近文件夹」两组渲染)。
pub fn main_menu_model(
    lang: &str,
    recent_files: &[(String, String)],
    recent_folders: &[(String, String)],
    workspace_open: bool,
) -> gio::Menu {
    let menu = gio::Menu::new();

    // ---- 文件(对齐 macOS fileMenu / Windows BuildFileMenu) ----
    let file = gio::Menu::new();
    let new_doc = gio::Menu::new();
    new_doc.append(Some(&label(lang, "Markdown 文件")), Some("win.newMarkdown"));
    new_doc.append(Some(&label(lang, "文本文件")), Some("win.newPlainText"));
    file.append_submenu(Some(&label(lang, "新建")), &new_doc);
    file.append(Some(&label(lang, "新建窗口")), Some("win.command::newWindow"));
    file.append(Some(&label(lang, "打开…")), Some("win.open"));
    file.append(Some(&label(lang, "以只读方式打开…")), Some("win.command::openReadOnly"));
    file.append(Some(&label(lang, "在新窗口中打开…")), Some("win.command::openInNewWindow"));
    file.append(Some(&label(lang, "打开文件夹…")), Some("win.openFolder"));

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
    file.append(
        Some(&label(lang, "恢复未保存的文件…")),
        Some("win.command::recoverUnsavedFiles"),
    );

    let file_save = section(&file);
    file_save.append(Some(&label(lang, "保存")), Some("win.save"));
    file_save.append(Some(&label(lang, "保存全部")), Some("win.command::saveAll"));
    file_save.append(Some(&label(lang, "另存为…")), Some("win.saveAs"));

    let file_export = section(&file);
    // 「导出…」打开导出窗口(PDF / HTML / 长图),对齐 macOS;不再按格式分菜单项。
    file_export.append(Some(&label(lang, "导出…")), Some("win.export"));
    file_export.append(Some(&label(lang, "打印…")), Some("win.print"));

    let file_workspace = section(&file);
    let has_workspace = workspace_open;
    file_workspace.append(
        Some(&label(lang, "在工作区定位")),
        Some("win.command::revealActiveTabInWorkspace"),
    );
    file_workspace.append(Some(&label(lang, "复制文件路径")), Some("win.command::copyActiveTabPath"));
    file_workspace.append(
        Some(&label(lang, "复制文件内容")),
        Some("win.command::copyActiveFileContents"),
    );
    file_workspace.append(Some(&label(lang, "重命名")), Some("win.command::renameActiveTab"));
    file_workspace.append(Some(&label(lang, "分享")), Some("win.share"));

    let file_close = section(&file);
    file_close.append(
        Some(&label(lang, "关闭当前标签页")),
        Some("win.command::closeCurrentTab"),
    );
    if has_workspace {
        file_close.append(Some(&label(lang, "关闭文件夹")), Some("win.command::closeFolder"));
    }
    menu.append_submenu(Some(&label(lang, "文件")), &file);

    // ---- 编辑 ----
    let edit = gio::Menu::new();
    command_item(&edit, lang, "撤销", "undo");
    command_item(&edit, lang, "重做", "redo");
    let edit_clip = section(&edit);
    command_item(&edit_clip, lang, "剪切", "cut");
    command_item(&edit_clip, lang, "拷贝", "copy");
    // 「复制为 › 纯文本 / Markdown / HTML」:对齐 macOS 的同名子菜单。HTML 那一项把选区的
    // HTML 源码作为纯文本复制(Windows 的「复制 HTML 源码」)。
    let copy_as = gio::Menu::new();
    command_item(&copy_as, lang, "纯文本", "copyPlain");
    command_item(&copy_as, lang, "Markdown", "copyMarkdown");
    command_item(&copy_as, lang, "HTML", "copyHtml");
    edit_clip.append_submenu(Some(&label(lang, "复制为")), &copy_as);
    command_item(&edit_clip, lang, "粘贴", "paste");
    command_item(&edit_clip, lang, "粘贴为纯文本", "pastePlainText");
    let edit_find = section(&edit);
    edit_find.append(Some(&label(lang, "查找与替换")), Some("win.find"));
    command_item(&edit_find, lang, "全选", "selectAll");
    menu.append_submenu(Some(&label(lang, "编辑")), &edit);

    // ---- 插入 ----
    let insert = gio::Menu::new();
    command_item(&insert, lang, "插入表格", "insertTable");
    command_item(&insert, lang, "水平线", "insertHorizontalRule");
    command_item(&insert, lang, "插入 Mermaid 图表", "insertMermaid");
    command_item(&insert, lang, "插入脚注…", "insertFootnote");
    let insert_math = section(&insert);
    command_item(&insert_math, lang, "行内公式", "insertMathInline");
    command_item(&insert_math, lang, "块级公式", "insertMathBlock");
    let insert_meta = section(&insert);
    command_item(&insert_meta, lang, "YAML 前置元数据", "showFrontMatter");
    menu.append_submenu(Some(&label(lang, "插入")), &insert);

    // ---- 格式 ----
    let format = gio::Menu::new();
    command_item(&format, lang, "加粗", "toggleBold");
    command_item(&format, lang, "斜体", "toggleItalic");
    command_item(&format, lang, "下划线", "toggleUnderline");
    command_item(&format, lang, "删除线", "toggleStrike");
    command_item(&format, lang, "高亮", "toggleHighlight");
    command_item(&format, lang, "行内代码", "toggleCode");
    let format_paragraph = section(&format);
    let paragraph_style = gio::Menu::new();
    command_item(&paragraph_style, lang, "正文", "setParagraph");
    // 标题级别与 macOS 的 levelName 一致:「一级标题」/「Heading 1」。
    for level in 1..=6u8 {
        let title = crate::l10n::heading_label(lang, level);
        paragraph_style.append(
            Some(&title),
            Some(&format!("win.command::setHeading{level}")),
        );
    }
    format_paragraph.append_submenu(Some(&label(lang, "段落样式")), &paragraph_style);
    let lists = gio::Menu::new();
    command_item(&lists, lang, "无序列表", "toggleBulletList");
    command_item(&lists, lang, "有序列表", "toggleOrderedList");
    command_item(&lists, lang, "任务列表", "toggleTaskList");
    format_paragraph.append_submenu(Some(&label(lang, "列表")), &lists);
    command_item(&format_paragraph, lang, "引用", "toggleBlockquote");
    command_item(&format_paragraph, lang, "代码块", "toggleCodeBlock");
    let alerts = gio::Menu::new();
    command_item(&alerts, lang, "备注", "insertAlertNote");
    command_item(&alerts, lang, "提示", "insertAlertTip");
    command_item(&alerts, lang, "重要", "insertAlertImportant");
    command_item(&alerts, lang, "注意", "insertAlertCaution");
    command_item(&alerts, lang, "警告", "insertAlertWarning");
    format_paragraph.append_submenu(Some(&label(lang, "提示框")), &alerts);
    let format_ops = section(&format);
    command_item(&format_ops, lang, "段前插入行", "insertLineBefore");
    command_item(&format_ops, lang, "段后插入行", "insertLineAfter");
    command_item(&format_ops, lang, "清除格式", "clearFormat");
    menu.append_submenu(Some(&label(lang, "格式")), &format);

    // ---- 视图 ----
    let view = gio::Menu::new();
    view.append(Some(&label(lang, "源码模式")), Some("win.sourceMode"));
    command_item(&view, lang, "显示侧栏", "toggleSidebar");
    command_item(&view, lang, "只读模式", "toggleReadOnlyMode");
    let view_zoom = section(&view);
    command_item(&view_zoom, lang, "放大", "zoomIn");
    command_item(&view_zoom, lang, "缩小", "zoomOut");
    command_item(&view_zoom, lang, "重置为100%", "resetZoom");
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

#[cfg(test)]
mod tests {
    use super::*;
    // 遍历菜单模型要 gio 的扩展 trait(MenuModelExt);整个 prelude 带进来。
    use gtk::gio::prelude::*;

    /// 菜单里每个条目的标签与完整动作(`win.command::copyHtml` 这样);有子菜单的条目往下递归,
    /// 路径用「 › » 连起来。标签与动作都是条目的属性:带参数的动作在模型里拆成
    /// `action`(`win.command`)与 `target`(`copyHtml`)两个属性,这里拼回去。
    ///
    /// 分段(append_section)在模型里是一个没有标签的条目,带一个 `section` 链接;它的条目在
    /// 界面上与上一段同级显示,所以进到分段里递归时路径前缀不变。
    fn entries(menu: &gio::MenuModel, prefix: &str, out: &mut Vec<(String, String)>) {
        let text = |index: i32, attribute: &str| {
            menu.item_attribute_value(index, attribute, None).and_then(|value| value.get::<String>()).unwrap_or_default()
        };
        for index in 0..menu.n_items() {
            let label = text(index, "label");
            let Some(section) = menu.item_link(index, "section") else {
                // 没有标签、也不是分段的条目(占位、分隔线)不算条目。
                if label.is_empty() {
                    continue;
                }
                let path = if prefix.is_empty() { label } else { format!("{prefix} › {label}") };
                match menu.item_link(index, "submenu") {
                    Some(submenu) => entries(&submenu, &path, out),
                    None => {
                        let action = text(index, "action");
                        let target = text(index, "target");
                        let detailed = if target.is_empty() { action } else { format!("{action}::{target}") };
                        out.push((path, detailed));
                    }
                }
                continue;
            };
            entries(&section, prefix, out);
        }
    }

    fn main_entries(lang: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let menu = main_menu_model(lang, &[], &[], false);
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
                ("纯文本", "win.command::copyPlain"),
                ("Markdown", "win.command::copyMarkdown"),
                ("HTML", "win.command::copyHtml"),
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
}
