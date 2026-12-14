// 命令路由:透传给内核 vs 宿主本地处理。
// 真源:macOS NativeMenuBuilder.performMenuCommand switch(桌面命令唯一蓝本,
// Windows 无等价表)。宿主集合 = macOS 中由 AppKit/文件系统/窗口处理的命令;
// 其余一律透传(前端对未知 command 忽略,行为与桌面一致)。
// Linux 首发映射差异(revealInFinder/share 等)在 ui 层按 id 再分派。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandRoute {
    /// 宿主本地处理(文件/窗口/剪贴板/导出/设置……),携带命令 id 字面量。
    Host(&'static str),
    /// 直接 `command` 消息透传给编辑器内核(调用方自持原始 id)。
    Passthrough,
}

/// macOS 宿主处理的命令全集(NativeMenuBuilder switch 的宿主分支)。
/// 透传集合由内核 command-state 驱动,无需在此枚举(默认透传)。
const HOST_COMMANDS: &[&str] = &[
    // 文档生命周期
    "new", "newPlainText", "open", "openReadOnly", "save", "saveAll", "saveAs",
    // 窗口/标签
    "newWindow", "openInNewWindow", "closeCurrentTab", "closeOtherTabs",
    // 关闭某个标签右边的全部标签(标签右键菜单;内核不认识这个 id)。
    "closeRightTabs",
    "renameActiveTab", "restoreClosedTab", "tabNext", "tabPrevious",
    // 切换到第 N 个标签(Alt+N,取自 Windows):id 带着从 1 起的序号,内核不认识它。
    "switchToTab1", "switchToTab2", "switchToTab3", "switchToTab4", "switchToTab5",
    "switchToTab6", "switchToTab7", "switchToTab8", "switchToTab9",
    // 剪贴板(宿主持系统剪贴板事实)
    "cut", "copy", "copyMarkdown", "copyPlain", "copyHtml",
    "paste", "pastePlainText", "copyLinkAddress",
    // 视图/窗口状态
    "find", "replace", "toggleSidebar", "workspaceTab", "outlineTab", "toggleDetachedOutline",
    "treeView", "listView", "toggleStatusBar", "toggleMenuBar", "sourceMode", "toggleReadOnlyMode",
    "zoomIn", "zoomOut", "resetZoom", "toggleFocusMode", "toggleFullScreen",
    "toggleFollowSystemTheme", "toggleCodeHighlight", "toggleEditorFocusMode",
    "toggleTypewriterMode",
    // 插入/对象宿主侧(选文件/URL/对话框)
    // 数学/脚注/Mermaid/代码块切换等内核自带无参实现:透传(不在此集合)。
    "insertLink", "insertImage", "insertImageFromUrl", "changeImage",
    "saveImageAs", "saveMermaidAs",
    // 调整图片大小:菜单 id 带着百分比,内核收的是 resizeImage 加文本参数(与 macOS 相同)。
    "resizeImage50", "resizeImage75", "resizeImage90", "resizeImage100",
    // 「设置缩放」的各档:id 带着百分比,由宿主直接设缩放(不走内核)。
    "setZoom50", "setZoom75", "setZoom90", "setZoom100", "setZoom110", "setZoom125", "setZoom150", "setZoom175", "setZoom200",
    "resetFootnoteLabel", "goToFootnoteReference",
    "clearFootnoteReferences", "deleteFootnote", "editMermaid",
    "rerenderMermaid", "deleteMermaid",
    "declareCodeLanguage", "copyCodeBlock", "editMath", "setMathNumber",
    "editTableCaption", "editImageCaption", "insertFootnote", "insertTable",
    // 导出/打印
    "export", "exportWithLastSettings", "print",
    // 工作区/文件系统
    "openFolder", "closeFolder", "copyActiveTabPath", "copyActiveFileContents",
    "revealActiveTabInWorkspace", "revealActiveTabInFinder",
    // 应用/设置/资源
    "showPreferences", "showAbout", "showThemeSettings", "showShortcuts",
    "checkForUpdates", "installOptionalFonts", "codeFormatterManager", "importTheme", "revealThemeFolder",
    "openWelcome", "openHelp", "openChangelog", "learnMarkdown",
    "recoverUnsavedFiles", "restartEditor", "shareActiveTab",
    "goToFootnoteDefinition", "deleteFootnoteReference", "openLink", "editLink",
];

pub fn route(command_id: &str) -> CommandRoute {
    match HOST_COMMANDS.iter().find(|candidate| **candidate == command_id) {
        Some(&host_id) => CommandRoute::Host(host_id),
        None => crate::data::help_documents::sample(command_id)
            .map_or(CommandRoute::Passthrough, |sample| CommandRoute::Host(sample.command)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_set_has_no_duplicate_or_kernel_overlap() {
        // 没有重复的 id。
        let mut seen = std::collections::HashSet::new();
        for id in HOST_COMMANDS {
            assert!(seen.insert(*id), "{id} 在宿主集合里出现两次");
        }
        // 直接作用于选区的内核命令不能进宿主集合:宿主没有对应的处理,进了就会被吞掉。
        for kernel_id in ["undo", "redo", "toggleBold", "duplicateParagraph"] {
            assert!(!HOST_COMMANDS.contains(&kernel_id), "{kernel_id} 误入宿主集合");
        }
        // 要先问用户、再带着参数发给内核的命令必须由宿主处理(参数在宿主对话框里拿)。
        // 取自各端都要宿主配合的命令:拿参数的对话框、选文件的图片命令、等回包的跳转。
        // 调整图片大小的 id 内核不认识,透传过去没有反应。
        for host_id in [
            "insertLink", "insertFootnote", "insertTable", "declareCodeLanguage", "setMathNumber",
            "insertImage", "changeImage", "saveImageAs", "goToFootnoteReference", "copyCodeBlock", "editMath", "editMermaid",
            "resizeImage50", "resizeImage75", "resizeImage90", "resizeImage100",
            "tabNext", "tabPrevious", "closeOtherTabs", "closeRightTabs", "switchToTab1", "switchToTab9", "toggleMenuBar",
            "setZoom50", "setZoom100", "setZoom200", "restartEditor",
        ] {
            assert!(HOST_COMMANDS.contains(&host_id), "{host_id} 应由宿主处理");
        }
    }
}
