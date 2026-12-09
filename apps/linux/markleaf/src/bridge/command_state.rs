// commandStateChanged 载荷的类型化视图:宿主命令的前提条件与右键菜单的结构都从这里读。
// 键名以内核 getEditorCommandState / resolveEditorActions 为准
// (tests/fixtures/command_state/ 里是从运行中的内核取到的真实载荷)。
use std::collections::BTreeMap;

use serde_json::Value;

/// 一个动作在 `actions` 表里的条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActionState {
    pub enabled: bool,
    pub checked: bool,
}

/// 选区的形态(内核 selectionScope)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionScope {
    Caret,
    Text,
    Cells,
    SingleObject,
    Mixed,
}

/// 光标所在对象的语义类别(内核 semanticContext)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticContext {
    OrdinaryBlock,
    FootnoteDefinition,
    FrontMatter,
    Table,
    Mermaid,
    Image,
    Math,
    CodeBlock,
}

/// 菜单 id → 内核动作名(对齐 macOS EditorSession.editorAction 的别名表)。
const ACTION_ALIASES: &[(&str, &str)] = &[
    ("copyPlain", "copyPlainText"),
    ("copyAs", "copyMarkdown"),
    ("insertLink", "setLink"),
    ("insertImageFromUrl", "insertImage"),
    ("rotateImage", "rotateImageClockwise"),
    ("declareCodeLanguage", "setCodeBlockLanguage"),
    ("editTableCaption", "setTableCaption"),
    ("editImageCaption", "setImageCaption"),
    ("sourceMode", "toggleSourceMode"),
    ("toggleEditorFocusMode", "setEditorFocusMode"),
    ("toggleTypewriterMode", "setEditorTypewriterMode"),
    ("resizeImage100", "resizeImage"),
    ("resizeImage75", "resizeImage"),
    ("resizeImage90", "resizeImage"),
    ("resizeImage50", "resizeImage"),
];

/// 只对单一对象成立的命令:选区是 `mixed` 时一律不可用。
const SCOPED_COMMANDS: &[&str] = &[
    "addRowBefore",
    "addRowAfter",
    "deleteRow",
    "addColumnBefore",
    "addColumnAfter",
    "deleteColumn",
    "fitTableContents",
    "distributeTableColumns",
    "resetTableWidths",
    "alignTableLeft",
    "alignTableCenter",
    "alignTableRight",
    "deleteTable",
    "setTableCaption",
    "editTableCaption",
    "setCodeBlockLanguage",
    "declareCodeLanguage",
    "formatCodeBlock",
    "exitCode",
];

fn action_name(command: &str) -> &str {
    ACTION_ALIASES.iter().find(|(menu, _)| *menu == command).map_or(command, |(_, action)| *action)
}

/// `commandStateChanged` 的载荷。字段按需取,缺失时取「未选中/不可用」。
#[derive(Debug, Clone, Default)]
pub struct CommandState {
    payload: Value,
    actions: BTreeMap<String, ActionState>,
}

impl CommandState {
    /// 从消息载荷解析;载荷不是对象时得到一个「什么都不可用」的状态。
    pub fn new(payload: Option<&Value>) -> Self {
        let payload = payload.cloned().unwrap_or(Value::Null);
        let actions = payload
            .get("actions")
            .and_then(Value::as_object)
            .map(|table| {
                table
                    .iter()
                    .map(|(name, entry)| {
                        let flag = |key: &str| entry.get(key).and_then(Value::as_bool).unwrap_or(false);
                        (name.clone(), ActionState { enabled: flag("enabled"), checked: flag("checked") })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { payload, actions }
    }

    fn flag(&self, key: &str) -> bool {
        self.payload.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.payload.get(key).and_then(Value::as_str).filter(|value| !value.is_empty())
    }

    /// 某个菜单命令对应的动作状态(对齐 macOS editorAction)。
    ///
    /// 菜单 id 与内核动作名不一定相同:别名表把它们对上。表格与代码块的一批命令
    /// 在选区跨了多种对象(`mixed`)时强制不可用,即使内核报它可用——那是内核对
    /// 单一对象的前提。表里没有这一项时按不可用处理:内核对每个命令都给条目,
    /// 缺条目说明状态还没到,不该让菜单项可点。
    pub fn action(&self, command: &str) -> ActionState {
        if SCOPED_COMMANDS.contains(&command) && self.selection_is_mixed() {
            return ActionState::default();
        }
        let name = action_name(command);
        self.actions.get(name).copied().unwrap_or_default()
    }

    /// 不含剪贴板规则的启用态(表格、代码块等命令的前提检查用这个)。
    pub fn action_enabled(&self, command: &str) -> bool {
        self.action(command).enabled
    }

    /// 内核的 `actions` 表里有没有这个菜单命令(按别名查)。表里有条目的命令,能不能点
    /// 由内核的状态决定——不管它最终由内核执行还是由宿主配合完成(拷贝、插入表格)。
    pub fn has_action(&self, command: &str) -> bool {
        self.actions.contains_key(action_name(command))
    }

    /// 菜单命令当前是否可点。粘贴的启用态取决于系统剪贴板有没有内容(宿主提供),
    /// 而不是文档状态;其余看 [`action`](Self::action)。
    pub fn command_enabled(&self, command: &str, clipboard_has_content: bool) -> bool {
        if matches!(command, "paste" | "pastePlainText") {
            return clipboard_has_content;
        }
        self.action(command).enabled
    }

    pub fn source_mode(&self) -> bool {
        self.flag("sourceMode")
    }

    pub fn read_only(&self) -> bool {
        self.flag("readOnly")
    }

    pub fn selection_scope(&self) -> SelectionScope {
        match self.text("selectionScope") {
            Some("text") => SelectionScope::Text,
            Some("cells") => SelectionScope::Cells,
            Some("singleObject") => SelectionScope::SingleObject,
            Some("mixed") => SelectionScope::Mixed,
            _ => SelectionScope::Caret,
        }
    }

    /// 选区是否跨了多种对象(例如同时选中了单元格和正文):表格与代码块的多数操作在这时不可用。
    pub fn selection_is_mixed(&self) -> bool {
        self.selection_scope() == SelectionScope::Mixed
    }

    pub fn semantic_context(&self) -> SemanticContext {
        match self.text("semanticContext") {
            Some("footnoteDefinition") => SemanticContext::FootnoteDefinition,
            Some("frontMatter") => SemanticContext::FrontMatter,
            Some("table") => SemanticContext::Table,
            Some("mermaid") => SemanticContext::Mermaid,
            Some("image") => SemanticContext::Image,
            Some("math") => SemanticContext::Math,
            Some("codeBlock") => SemanticContext::CodeBlock,
            _ => SemanticContext::OrdinaryBlock,
        }
    }

    // ---- 对象上下文(空 = 光标不在这个对象里) ----

    /// 选区所在的链接地址。
    pub fn link_href(&self) -> Option<&str> {
        self.text("linkHref")
    }

    /// 图片或表格的标题(内核对两者用同一个键)。
    pub fn caption(&self) -> Option<&str> {
        self.text("caption")
    }

    pub fn image_selected(&self) -> bool {
        self.flag("imageSelected")
    }

    /// 选中图片的 Markdown 路径(可能是相对路径)。
    pub fn image_source(&self) -> Option<&str> {
        self.text("imageSource")
    }

    pub fn math_block(&self) -> bool {
        self.flag("mathBlock")
    }

    pub fn math_inline(&self) -> bool {
        self.flag("mathInline")
    }

    /// 块级公式末尾 `\tag{…}` 里的编号。
    pub fn math_number(&self) -> Option<&str> {
        self.text("mathNumber")
    }

    pub fn code_block(&self) -> bool {
        self.flag("codeBlock")
    }

    pub fn code_block_language(&self) -> Option<&str> {
        self.text("codeBlockLanguage")
    }

    /// 代码块或 front matter 的全文(「复制整段代码」用)。
    pub fn code_block_text(&self) -> Option<&str> {
        self.text("codeBlockText")
    }

    /// 光标所在的脚注定义的标识。
    pub fn footnote_definition_label(&self) -> Option<&str> {
        self.text("footnoteDefinitionLabel")
    }

    /// 选中的脚注引用的标识。
    pub fn footnote_reference_label(&self) -> Option<&str> {
        self.text("footnoteReferenceLabel")
    }

    pub fn mermaid_selected(&self) -> bool {
        self.flag("mermaidSelected")
    }

    /// 图表是否已经渲染出图(另存为图片的前提)。
    pub fn mermaid_rendered(&self) -> bool {
        self.flag("mermaidRendered")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 从运行中的内核取到的真实载荷(光标在普通段落里)。
    fn paragraph() -> CommandState {
        let json = include_str!("../../tests/fixtures/command_state/paragraph.json");
        CommandState::new(Some(&serde_json::from_str(json).expect("夹具是合法 JSON")))
    }

    fn with(fields: serde_json::Value) -> CommandState {
        let mut payload = serde_json::from_str::<Value>(include_str!("../../tests/fixtures/command_state/paragraph.json"))
            .expect("夹具是合法 JSON");
        for (key, value) in fields.as_object().expect("夹具改动是对象") {
            payload[key] = value.clone();
        }
        CommandState::new(Some(&payload))
    }

    #[test]
    fn reads_the_real_paragraph_state() {
        let state = paragraph();
        assert_eq!(state.semantic_context(), SemanticContext::OrdinaryBlock);
        assert_eq!(state.selection_scope(), SelectionScope::Caret);
        assert!(!state.source_mode() && !state.read_only());
        // 段落里可用的编辑命令。
        for enabled in ["insertImage", "insertTable", "insertFootnote", "setLink", "setParagraph", "setHeading1", "undo"] {
            assert!(state.action_enabled(enabled), "{enabled}");
        }
        // 光标不在这些对象里:对应的命令全部禁用。
        for disabled in ["changeImage", "editMath", "setMathNumber", "editMermaid", "copyCodeBlock", "setTableCaption", "resetFootnoteLabel"] {
            assert!(!state.action_enabled(disabled), "{disabled}");
        }
        // 段落样式里勾选的是「正文」。
        assert!(state.action("setParagraph").checked);
        assert!(!state.action("setHeading1").checked);
        // 对象上下文都是空的。
        assert_eq!(state.link_href(), None);
        assert_eq!(state.caption(), None);
        assert_eq!(state.math_number(), None);
        assert_eq!(state.code_block_language(), None);
        assert_eq!(state.footnote_definition_label(), None);
    }

    #[test]
    fn unknown_actions_are_disabled() {
        let state = paragraph();
        // 表里没有的动作按不可用处理,而不是可点。
        assert_eq!(state.action("no-such-command"), ActionState::default());
        assert!(!state.action_enabled("no-such-command"));
    }

    #[test]
    fn empty_strings_count_as_absent() {
        // 内核对「没有语言」发的是空串;宿主把它当成未设置。
        let state = with(serde_json::json!({ "codeBlockLanguage": "" }));
        assert_eq!(state.code_block_language(), None);
        let state = with(serde_json::json!({ "codeBlockLanguage": "rust" }));
        assert_eq!(state.code_block_language(), Some("rust"));
    }

    #[test]
    fn object_context_drives_semantic_context() {
        for (fields, expected) in [
            (serde_json::json!({ "semanticContext": "image", "imageSelected": true, "imageSource": "./a.png" }), SemanticContext::Image),
            (serde_json::json!({ "semanticContext": "table", "inTable": true, "caption": "表题" }), SemanticContext::Table),
            (serde_json::json!({ "semanticContext": "codeBlock", "codeBlock": true, "codeBlockLanguage": "rust", "codeBlockText": "fn main() {}" }), SemanticContext::CodeBlock),
            (serde_json::json!({ "semanticContext": "math", "mathBlock": true, "mathNumber": "1.1" }), SemanticContext::Math),
            (serde_json::json!({ "semanticContext": "footnoteDefinition", "footnoteDefinitionLabel": "注-1" }), SemanticContext::FootnoteDefinition),
            (serde_json::json!({ "semanticContext": "mermaid", "mermaidSelected": true, "mermaidRendered": true }), SemanticContext::Mermaid),
            // 不认识的值按普通块处理。
            (serde_json::json!({ "semanticContext": "somethingNew" }), SemanticContext::OrdinaryBlock),
        ] {
            let state = with(fields);
            assert_eq!(state.semantic_context(), expected);
        }
        let state = with(serde_json::json!({ "imageSelected": true, "imageSource": "./a.png", "caption": "图题" }));
        assert!(state.image_selected());
        assert_eq!(state.image_source(), Some("./a.png"));
        assert_eq!(state.caption(), Some("图题"));
        let state = with(serde_json::json!({ "mathBlock": true, "mathNumber": "1.1" }));
        assert!(state.math_block() && !state.math_inline());
        assert_eq!(state.math_number(), Some("1.1"));
        let state = with(serde_json::json!({ "codeBlock": true, "codeBlockText": "fn main() {}" }));
        assert_eq!(state.code_block_text(), Some("fn main() {}"));
        let state = with(serde_json::json!({ "footnoteReferenceLabel": "ref-7", "footnoteDefinitionLabel": "def-7", "linkHref": "https://example.com" }));
        assert_eq!(state.footnote_reference_label(), Some("ref-7"));
        assert_eq!(state.footnote_definition_label(), Some("def-7"));
        assert_eq!(state.link_href(), Some("https://example.com"));
        let state = with(serde_json::json!({ "mermaidSelected": true, "mermaidRendered": true }));
        assert!(state.mermaid_selected() && state.mermaid_rendered());
    }

    #[test]
    fn selection_scope_and_mode_flags() {
        let state = with(serde_json::json!({ "selectionScope": "mixed", "sourceMode": true, "readOnly": true }));
        assert_eq!(state.selection_scope(), SelectionScope::Mixed);
        assert!(state.selection_is_mixed());
        assert!(state.source_mode() && state.read_only());
        for (value, expected) in [("text", SelectionScope::Text), ("cells", SelectionScope::Cells), ("singleObject", SelectionScope::SingleObject)] {
            assert_eq!(with(serde_json::json!({ "selectionScope": value })).selection_scope(), expected);
        }
        // 缺失或未知的取值按折叠光标处理。
        assert_eq!(with(serde_json::json!({ "selectionScope": null })).selection_scope(), SelectionScope::Caret);
    }

    #[test]
    fn menu_ids_resolve_to_kernel_action_names() {
        // 菜单 id 与内核动作名不同的命令经别名表对上;别名之外的原样查。
        for (menu, action) in [("insertLink", "setLink"), ("editTableCaption", "setTableCaption"), ("rotateImage", "rotateImageClockwise")] {
            assert_eq!(action_name(menu), action);
        }
        assert_eq!(action_name("insertImage"), "insertImage");
        assert_eq!(action_name("no-such-command"), "no-such-command");
        // 段落里 setLink 可用,所以「插入超链接」也可用。
        assert!(paragraph().action_enabled("insertLink"));
        // 光标不在图片上:「更换图片」不可用。
        assert!(!paragraph().action_enabled("changeImage"));
    }

    #[test]
    fn scoped_commands_are_disabled_on_mixed_selections() {
        // 光标在表格的单元格里:setTableCaption 可用。
        let in_table = with(serde_json::json!({
            "semanticContext": "table", "inTable": true, "selectionScope": "cells",
            "actions": { "setTableCaption": { "enabled": true, "checked": false } },
        }));
        assert!(in_table.action_enabled("editTableCaption"));
        // 选区跨了多种对象:即使内核报可用,宿主也按不可用处理。
        let mixed = with(serde_json::json!({
            "selectionScope": "mixed",
            "actions": { "setTableCaption": { "enabled": true, "checked": false }, "insertImage": { "enabled": true, "checked": false } },
        }));
        assert!(!mixed.action_enabled("editTableCaption"));
        assert!(!mixed.action_enabled("setCodeBlockLanguage"));
        // 作用域规则之外的命令不受影响。
        assert!(mixed.action_enabled("insertImage"));
    }

    #[test]
    fn pasting_depends_on_the_clipboard_not_the_document() {
        let state = with(serde_json::json!({ "actions": { "paste": { "enabled": false, "checked": false } } }));
        assert!(state.command_enabled("paste", true));
        assert!(!state.command_enabled("paste", false));
        assert!(state.command_enabled("pastePlainText", true));
        // 其余命令不看剪贴板。
        assert!(!state.command_enabled("insertImage", true));
        assert!(paragraph().command_enabled("insertImage", false));
    }

    #[test]
    fn missing_payload_disables_everything() {
        let state = CommandState::new(None);
        assert_eq!(state.semantic_context(), SemanticContext::OrdinaryBlock);
        assert!(!state.action_enabled("insertImage"));
        assert_eq!(state.link_href(), None);
        // 载荷不是对象(比如 null)也一样。
        let null = Value::Null;
        assert!(!CommandState::new(Some(&null)).action_enabled("setLink"));
    }

    #[test]
    fn status_payloads_carry_no_actions() {
        // 右键菜单曾经读的是 editorStatusChanged。那条消息只有统计与行列位置,没有 actions
        // 也没有 semanticContext:按它搭的菜单,对象分枝从不生效,每一项都可点。把事实钉住,
        // 内核哪天改了载荷结构,这里会先发现。
        let json = include_str!("../../tests/fixtures/command_state/editor_status.json");
        let payload: Value = serde_json::from_str(json).expect("夹具是合法 JSON");
        assert!(payload.get("actions").is_none());
        assert!(payload.get("semanticContext").is_none());
        let state = CommandState::new(Some(&payload));
        assert_eq!(state.semantic_context(), SemanticContext::OrdinaryBlock);
        assert!(!state.action_enabled("copy"));
    }
}
