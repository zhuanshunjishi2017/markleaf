// 四语言 L10n 测试:对齐 macOS L10n 语义——以简体中文原文为键,
// zh-Hans 直返原文,其余语言查表,缺键回退原文;未知语言返回 None。
use markleaf::l10n::{tr, SUPPORTED_LANGUAGES};

/// 每种语言确有分歧的键(用于"必须不同于原文"断言;
/// 日文与简中共享大量汉字词,如"保存/格式",故按语言各列)。
const DIVERGENT_KEYS: &[(&str, &[&str])] = &[
    ("zh-Hant", &["文件", "编辑", "视图", "导出", "帮助", "设置", "打开", "保存", "另存为", "打印"]),
    ("en-US", &["文件", "编辑", "视图", "打开", "保存", "查找", "设置", "大纲", "未命名", "另存为…", "取消"]),
    ("ja-JP", &["文件", "编辑", "视图", "打开", "另存为", "帮助", "设置", "大纲", "未命名", "另存为…", "取消"]),
];

/// 恢复对话框用到的词条(「打开」「保存」已在上表)。
const RECOVERY_KEYS: &[&str] = &[
    "恢复未保存的文档",
    "检测到 1 个未保存的文档。请选择要恢复的快照：",
    "检测到 %d 个未保存的文档。请选择要恢复的快照：",
    "名称", "时间", "原路径", "未命名文档", "（未保存）",
    "另存为…", "丢弃", "全部丢弃", "取消", "好",
    "未发现需要恢复的文件。", "恢复的文档", "原文件已不存在", "保存失败：%@",
];

const MENU_KEYS: &[&str] = &[
    "文件", "编辑", "视图", "格式", "插入", "导出", "帮助", "设置",
    "打开", "保存", "另存为", "新建文档", "打印", "工作区", "大纲",
    "关闭标签", "查找", "替换", "加粗", "斜体", "源码模式",
    "导出 HTML", "导出 PDF", "导出长图", "深色模式", "浅色模式", "跟随系统",
    "搜索文档", "全部保存", "新建窗口", "上一次编辑位置", "行数", "字符数", "未命名",
];

#[test]
fn zh_hans_returns_original_text() {
    for key in MENU_KEYS {
        assert_eq!(tr("zh-Hans", key).as_deref(), Some(*key), "zh-Hans 直返原文:{key}");
    }
}

#[test]
fn all_languages_translate_every_shell_key() {
    for lang in SUPPORTED_LANGUAGES {
        if *lang == "zh-Hans" {
            continue;
        }
        for key in MENU_KEYS {
            let value = tr(lang, key);
            assert!(value.is_some(), "{lang} 缺键 {key}");
        }
    }
}

#[test]
fn divergent_keys_must_differ_from_original() {
    for (lang, keys) in DIVERGENT_KEYS {
        for key in *keys {
            let value = tr(lang, key).unwrap_or_else(|| panic!("{lang} 缺键 {key}"));
            assert_ne!(value.as_str(), *key, "{lang} 键 {key} 未翻译(回退原文)");
        }
    }
}

#[test]
fn unknown_key_falls_back_to_original_for_known_language() {
    // macOS 语义:tables[language]?[text] ?? text——缺键不返回 None。
    assert_eq!(tr("en-US", "尚未收录的词条").as_deref(), Some("尚未收录的词条"));
}

#[test]
fn unknown_language_returns_none() {
    assert_eq!(tr("xx-XX", "打开"), None);
}

#[test]
fn zh_hant_differs_from_zh_hans_on_divergent_words() {
    assert_ne!(tr("zh-Hans", "文件").as_deref(), tr("zh-Hant", "文件").as_deref());
    assert_eq!(tr("zh-Hant", "设置").as_deref(), Some("設定"));
}

#[test]
fn untitled_base_name_matches_macos_translations() {
    // 标签标题「未命名 N」的基础名,译文与 macOS L10n 一致。
    assert_eq!(tr("zh-Hans", "未命名").as_deref(), Some("未命名"));
    assert_eq!(tr("zh-Hant", "未命名").as_deref(), Some("未命名"));
    assert_eq!(tr("en-US", "未命名").as_deref(), Some("Untitled"));
    assert_eq!(tr("ja-JP", "未命名").as_deref(), Some("無題"));
}

#[test]
fn every_language_translates_the_recovery_dialog_keys() {
    for lang in SUPPORTED_LANGUAGES {
        if *lang == "zh-Hans" {
            continue;
        }
        for key in RECOVERY_KEYS {
            // 繁体的「取消」「好」与简体同形、日文的「（未保存）」沿用同一写法
            // (与 macOS 文案一致),都属正常译文;其余须有实际译文。
            let same_as_key = (*lang == "zh-Hant" && matches!(*key, "取消" | "好"))
                || (*lang == "ja-JP" && *key == "（未保存）");
            assert!(tr(lang, key).is_some(), "{lang} 缺键 {key}");
            if !same_as_key {
                assert_ne!(tr(lang, key).as_deref(), Some(*key), "{lang} 键 {key} 未翻译(回退原文)");
            }
        }
    }
}

#[test]
fn recovery_dialog_key_translations_match_macos() {
    assert_eq!(tr("en-US", "恢复未保存的文档").as_deref(), Some("Recover Unsaved Documents"));
    assert_eq!(tr("en-US", "未发现需要恢复的文件。").as_deref(), Some("No files need to be recovered."));
    assert_eq!(tr("en-US", "全部丢弃").as_deref(), Some("Discard All"));
    assert_eq!(tr("ja-JP", "恢复未保存的文档").as_deref(), Some("未保存ドキュメントを復元"));
    assert_eq!(tr("ja-JP", "（未保存）").as_deref(), Some("（未保存）"));
    assert_eq!(tr("zh-Hant", "原文件已不存在").as_deref(), Some("原始檔案已不存在"));
}
