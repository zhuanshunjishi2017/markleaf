// 未保存的修改怎么处置(对齐 macOS 的 DocumentDispositionPolicy)。关标签、转只读、关窗、
// 退出都从这里拿「要不要问、问哪一种、按钮上写什么」,确认框与保存只有一份。
//
// 关标签、关窗与退出默认逐个确认;开启自动保存后,已有文件且可写的脏文档直接保存。
// 切换标签另走 TabSwitchSavePolicy:不弹确认框,未命名文档只补恢复快照。
use crate::l10n::trf;

/// 文案查表;zh-Hans 直返原文,缺键回退原文。
fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 要不要问、问哪一种。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 文档是干净的:不必问,直接往下走。
    Proceed,
    /// 有文件、有修改且可写,自动保存已开启:直接保存,不弹确认。
    AutoSave,
    /// 有文件、有修改:问「保存 / 不保存 / 取消」。
    PromptSaved,
    /// 没有文件(未命名文档):问「保存… / 删除 / 取消」。
    PromptUntitled,
}

/// 确认框上除了固定「取消」之外的两个按钮,按用户看到的次序(从左到右)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Buttons {
    /// 保存(有路径直接存,没有就先另存为)。
    pub save: &'static str,
    /// 放弃修改。
    pub discard: &'static str,
}

/// 响应 id(稳定 ASCII;按钮上的字按界面语言翻译)。
pub const RESPONSE_CANCEL: &str = "cancel";
pub const RESPONSE_DISCARD: &str = "discard";
pub const RESPONSE_SAVE: &str = "save";

/// 这个标签此刻要不要问、问哪一种。
///
/// 与 macOS 相同的几点:干净的文档不问;有文件的就问「保存」,没有文件的问「保存…」
/// (保存之前先选位置)。
pub fn decision(dirty: bool, has_file: bool) -> Decision {
    if !dirty {
        return Decision::Proceed;
    }
    if has_file {
        Decision::PromptSaved
    } else {
        Decision::PromptUntitled
    }
}

/// 关标签、关窗、退出与转只读共用:自动保存只对已有文件且可写的脏文档生效。
pub fn decision_for_close(dirty: bool, has_file: bool, writable: bool, auto_save: bool) -> Decision {
    if dirty && has_file && writable && auto_save {
        Decision::AutoSave
    } else {
        decision(dirty, has_file)
    }
}

/// 切换标签不弹保存确认(对齐 macOS TabSwitchSavePolicy)。未命名文档不能自动保存,
/// 但切换前补一份恢复快照;已有文件的脏文档按设置直接保存或先留着。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabSwitchAction {
    Nothing,
    Save,
    SnapshotOnly,
}

pub fn tab_switch_action(dirty: bool, has_file: bool, save_on_switch: bool) -> TabSwitchAction {
    if !dirty {
        TabSwitchAction::Nothing
    } else if !has_file {
        TabSwitchAction::SnapshotOnly
    } else if save_on_switch {
        TabSwitchAction::Save
    } else {
        TabSwitchAction::Nothing
    }
}

/// 响应 id 对应的选择:取消(连关闭对话框、按 Esc 都算)、放弃、保存。
pub fn choice_of(response: &str) -> Option<Choice> {
    match response {
        RESPONSE_CANCEL => Some(Choice::Cancel),
        RESPONSE_DISCARD => Some(Choice::Discard),
        RESPONSE_SAVE => Some(Choice::Save),
        _ => None,
    }
}

/// 用户在确认框里的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Save,
    /// 放弃修改。有文件的文档,磁盘上是上一次保存的内容;未命名文档的内容就此没了。
    Discard,
    Cancel,
}

/// 标题。未命名文档不报名字:「未命名 3」放进「是否保存对「…」的修改」读起来别扭,
/// 用 macOS 的问法。
pub fn heading(decision: Decision, name: &str, lang: &str) -> String {
    match decision {
        Decision::PromptSaved => trf(lang, "是否保存对“%@”的修改？", &[&name.to_string()]),
        Decision::PromptUntitled => tr(lang, "是否保存此文档？"),
        Decision::Proceed | Decision::AutoSave => String::new(),
    }
}

/// 说明:未命名文档丢弃之后内容就没了;有文件的说更改会丢。
pub fn body(decision: Decision, lang: &str) -> String {
    match decision {
        Decision::PromptUntitled => tr(lang, "如果不保存，这个文档将被删除。"),
        _ => tr(lang, "如果不保存，您的更改将会丢失。"),
    }
}

/// 按钮上的字(简体原文为键;调用方经 tr 取译文)。
pub fn buttons(decision: Decision) -> Buttons {
    Buttons {
        save: match decision {
            Decision::PromptUntitled => "保存…",
            Decision::Proceed | Decision::AutoSave => "",
            _ => "保存",
        },
        discard: match decision {
            Decision::PromptUntitled => "删除",
            Decision::Proceed | Decision::AutoSave => "",
            _ => "不保存",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l10n::{has_entry, TRANSLATED_LANGUAGES};

    #[test]
    fn closing_auto_saves_only_writable_saved_documents_when_enabled() {
        use super::decision_for_close;
        // 自动保存不能绕过未命名、只读/不可写或干净文档的既有规则。
        assert_eq!(decision_for_close(false, true, true, true), Decision::Proceed);
        assert_eq!(decision_for_close(true, false, true, true), Decision::PromptUntitled);
        assert_eq!(decision_for_close(true, true, false, true), Decision::PromptSaved);
        assert_eq!(decision_for_close(true, true, true, false), Decision::PromptSaved);
        assert_eq!(decision_for_close(true, true, true, true), Decision::AutoSave);
    }

    #[test]
    fn switching_tabs_saves_or_snapshots_without_a_prompt() {
        use super::{tab_switch_action, TabSwitchAction};
        assert_eq!(tab_switch_action(false, true, true), TabSwitchAction::Nothing);
        assert_eq!(tab_switch_action(true, false, true), TabSwitchAction::SnapshotOnly);
        assert_eq!(tab_switch_action(true, true, false), TabSwitchAction::Nothing);
        assert_eq!(tab_switch_action(true, true, true), TabSwitchAction::Save);
    }

    #[test]
    fn clean_documents_are_not_asked() {
        // 干净的文档不问,有没有文件都一样。
        assert_eq!(decision(false, false), Decision::Proceed);
        assert_eq!(decision(false, true), Decision::Proceed);
    }

    #[test]
    fn dirty_documents_are_asked_by_whether_they_have_a_file() {
        assert_eq!(decision(true, true), Decision::PromptSaved);
        assert_eq!(decision(true, false), Decision::PromptUntitled);
    }

    #[test]
    fn every_response_maps_to_one_choice() {
        assert_eq!(choice_of(RESPONSE_CANCEL), Some(Choice::Cancel));
        assert_eq!(choice_of(RESPONSE_DISCARD), Some(Choice::Discard));
        assert_eq!(choice_of(RESPONSE_SAVE), Some(Choice::Save));
        // 对话框自己发出来的、不认识的响应不当成任何选择。
        assert_eq!(choice_of(""), None);
        assert_eq!(choice_of("close"), None);
    }

    #[test]
    fn the_two_prompts_differ_only_in_the_save_and_discard_buttons() {
        // 有文件的文档「保存」「不保存」;未命名文档要选位置,丢弃就是删除。
        let saved = buttons(Decision::PromptSaved);
        let untitled = buttons(Decision::PromptUntitled);
        assert_eq!((saved.save, saved.discard), ("保存", "不保存"));
        assert_eq!((untitled.save, untitled.discard), ("保存…", "删除"));
    }

    #[test]
    fn prompts_have_a_text_in_every_language() {
        for lang in TRANSLATED_LANGUAGES {
            assert!(has_entry(lang, "是否保存对“%@”的修改？"), "{lang}");
            assert!(has_entry(lang, "是否保存此文档？"), "{lang}");
            assert!(has_entry(lang, "如果不保存，这个文档将被删除。"), "{lang}");
            assert!(has_entry(lang, "如果不保存，您的更改将会丢失。"), "{lang}");
            for decision in [Decision::PromptSaved, Decision::PromptUntitled] {
                let buttons = buttons(decision);
                assert!(has_entry(lang, buttons.save), "{lang}: {}", buttons.save);
                assert!(has_entry(lang, buttons.discard), "{lang}: {}", buttons.discard);
            }
        }
    }

    #[test]
    fn the_name_goes_into_the_heading_of_the_saved_prompt() {
        assert_eq!(heading(Decision::PromptSaved, "notes.md", "en-US"), "Do you want to save the changes to “notes.md”?");
        // 未命名文档的标题里不出现「未命名 N」。
        let untitled = heading(Decision::PromptUntitled, "未命名 3", "zh-Hans");
        assert_eq!(untitled, "是否保存此文档？");
        assert!(!untitled.contains("未命名"), "{untitled}");
    }

    #[test]
    fn the_body_follows_the_prompt() {
        assert_eq!(body(Decision::PromptUntitled, "en-US"), "This document will be deleted if you don’t save it.");
        assert_eq!(body(Decision::PromptSaved, "zh-Hant"), "如果不儲存，您的更改將會遺失。");
    }
}
