// 本地化契约。四语言 L10n 语义对齐 macOS:以简体中文原文为键,zh-Hans 直返原文,
// 其余语言查表,缺键回退原文;未知语言返回 None。
//
// 除了语义,这里还扫描库源码(词法与角色判定在 src/l10n/audit.rs,有单测):
// - 经翻译助手传入的每个键,三种语言都必须有译文;
// - 界面文案不许绕开助手硬编码中文;
// - Linux 补充表条目齐全、不与桌面表重复、无死键、占位符与键一致。
use markleaf::l10n::audit::{self, Role};
use markleaf::l10n::{
    desktop_has, desktop_lookup, has_entry, heading_label, lookup, set_language, supplement_entries,
    supplement_has, supplement_overrides, t, tr, trf, TRANSLATED_LANGUAGES,
};

fn manifest_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// ---- 语义 ----

#[test]
fn zh_hans_returns_the_key_and_unknown_language_returns_none() {
    assert_eq!(tr("zh-Hans", "打开").as_deref(), Some("打开"));
    assert_eq!(tr("xx-XX", "打开"), None);
    assert_eq!(lookup("fr-FR", "打开"), None);
}

#[test]
fn missing_key_falls_back_to_the_key_for_known_languages() {
    // macOS 语义:tables[language]?[text] ?? text——缺键不返回 None。
    for lang in TRANSLATED_LANGUAGES {
        assert_eq!(tr(lang, "尚未收录的词条").as_deref(), Some("尚未收录的词条"), "{lang}");
    }
}

#[test]
fn desktop_strings_come_from_the_macos_tables() {
    // 与 macOS 相同的几处译文,防止两端文案漂移。
    assert_eq!(tr("en-US", "未命名").as_deref(), Some("Untitled"));
    assert_eq!(tr("ja-JP", "未命名").as_deref(), Some("無題"));
    assert_eq!(tr("zh-Hant", "未命名").as_deref(), Some("未命名"));
    assert_eq!(tr("en-US", "恢复未保存的文档").as_deref(), Some("Recover Unsaved Documents"));
    assert_eq!(tr("en-US", "未发现需要恢复的文件。").as_deref(), Some("No files need to be recovered."));
    assert_eq!(tr("zh-Hant", "原文件已不存在").as_deref(), Some("原始檔案已不存在"));
    assert_eq!(tr("en-US", "按上次设置导出").as_deref(), Some("Export with Last Settings"));
    assert_eq!(tr("ja-JP", "共 %d 页").as_deref(), Some("全 %d ページ"));
    assert_eq!(tr("zh-Hant", "页眉").as_deref(), Some("頁首"));
    assert_eq!(tr("en-US", "浅色").as_deref(), Some("Light"));
    assert_eq!(tr("ja-JP", "网页(衬线字体)").as_deref(), Some("Web（セリフ）"));
    // 标题级别与 macOS levelName 一致:中文用「一/二/…」,英文、日文用数字。
    assert_eq!(heading_label("zh-Hans", 1), "一级标题");
    assert_eq!(heading_label("zh-Hant", 6), "六級標題");
    assert_eq!(heading_label("en-US", 3), "Heading 3");
    assert_eq!(heading_label("ja-JP", 2), "見出し 2");
    assert_eq!(heading_label("zh-Hans", 9), "9级标题");
}

#[test]
fn linux_supplement_entries_are_served() {
    assert_eq!(tr("en-US", "没有可导出的文档").as_deref(), Some("No document to export"));
    assert_eq!(tr("zh-Hant", "导出选区为 HTML…").as_deref(), Some("匯出選取範圍為 HTML…"));
    assert_eq!(tr("ja-JP", "预览失败（仍可导出）").as_deref(), Some("プレビューを表示できません（書き出しは可能です）"));
}

#[test]
fn margin_summary_override_uses_a_real_line_break() {
    // macOS 表里这条的译文是字面的反斜杠 n;Linux 用真正的换行盖掉它。
    let text = tr("en-US", "上: %@mm, 下: %@mm\n左: %@mm, 右: %@mm").unwrap();
    assert_eq!(text, "Top: %@mm, Bottom: %@mm\nLeft: %@mm, Right: %@mm");
}

#[test]
fn process_language_helpers_follow_set_language() {
    // 进程级语言是全局状态:本测试只在一个集成测试进程里改动它,结束后复位。
    set_language("en-US");
    assert_eq!(t("文件"), "File");
    assert_eq!(trf("ja-JP", "缩放 %d%%", &[&125]), "ズーム 125%");
    set_language("ja-JP");
    assert_eq!(t("文件"), "ファイル");
    set_language("xx-XX");
    assert_eq!(t("文件"), "文件", "未知语言回落到默认的简体中文");
    set_language("zh-Hans");
}

#[test]
fn has_entry_distinguishes_translated_from_fallback() {
    assert!(has_entry("en-US", "文件"));
    assert!(has_entry("zh-Hans", "任何键都算有"));
    assert!(!has_entry("en-US", "尚未收录的词条"));
    assert!(!has_entry("xx-XX", "文件"));
}

// ---- 源码扫描 ----

/// 沿 mod 声明收集的库源码(不含 bin、不含测试目录)。
fn sources() -> Vec<(String, String)> {
    audit::library_sources(&manifest_dir().join("src").join("lib.rs"))
}

#[test]
fn every_key_used_in_the_sources_is_translated_in_every_language() {
    let sources = sources();
    assert!(sources.len() > 30, "源码收集不完整:{:?}", sources.iter().map(|(name, _)| name).collect::<Vec<_>>());
    let mut missing = Vec::new();
    for key in audit::used_keys(&sources) {
        for lang in TRANSLATED_LANGUAGES {
            if !has_entry(lang, &key) {
                missing.push(format!("{lang} 缺 {key:?}"));
            }
        }
    }
    assert!(missing.is_empty(), "以下键缺少译文(新词条写进 src/l10n/supplement.rs):\n{}", missing.join("\n"));
}

#[test]
fn no_chinese_ui_text_is_hardcoded() {
    // 界面文案必须经翻译助手;协议文本(如 insertImage 的「路径⏎图片」)按值放行。
    let hardcoded = audit::hardcoded(&sources());
    let listing = hardcoded
        .iter()
        .map(|literal| format!("{}:{}  {:?}", literal.file, literal.line, literal.value))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(hardcoded.is_empty(), "以下界面文案绕开了翻译助手:\n{listing}");
}

#[test]
fn roles_are_assigned_for_the_whole_library() {
    // 扫描本身要覆盖到代码:键的数量说明词法与角色判定在真实源码上工作正常。
    let literals = audit::cjk_literals(&sources());
    let keys = literals.iter().filter(|literal| literal.role == Role::Key).count();
    assert!(keys > 250, "识别出的翻译键过少({keys}),词法或角色判定可能失效");
    assert!(literals.iter().all(|literal| !literal.file.starts_with("l10n/")), "l10n 模块自身不参与检查");
}

// ---- 补充表卫生 ----

/// 文案里占位符的多重集(`%@`、`%d`、`%%`)。译文必须与键用同一组占位。
fn placeholders(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        let after = &rest[at + 1..];
        if after.starts_with('%') || after.starts_with('@') || after.starts_with('d') {
            found.push(&after[..1]);
            rest = &after[1..];
        } else {
            rest = after;
        }
    }
    let mut normalized: Vec<&str> = found.iter().map(|kind| if *kind == "%" { "%%" } else { kind }).collect();
    normalized.sort_unstable();
    normalized
}

fn check_entry(key: &str, zh_hant: &str, en_us: &str, ja_jp: &str, problems: &mut Vec<String>) {
    for (lang, value) in [("zh-Hant", zh_hant), ("en-US", en_us), ("ja-JP", ja_jp)] {
        if value.trim().is_empty() {
            problems.push(format!("{lang} 译文为空:{key:?}"));
        }
        if placeholders(key) != placeholders(value) {
            problems.push(format!("{lang} 占位符与键不一致:{key:?} → {value:?}"));
        }
    }
}

#[test]
fn supplement_entries_are_complete_and_do_not_shadow_the_desktop_table() {
    let mut problems = Vec::new();
    let mut keys = std::collections::BTreeSet::new();
    for (key, zh_hant, en_us, ja_jp) in supplement_entries() {
        if !keys.insert(*key) {
            problems.push(format!("补充表重复的键:{key:?}"));
        }
        check_entry(key, zh_hant, en_us, ja_jp, &mut problems);
        // 桌面表已有的译文不该在这里重抄一遍;确要改它的放 OVERRIDES。
        if desktop_has("en-US", key) {
            problems.push(format!("桌面表已有此键,不应进补充表:{key:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn supplement_overrides_really_replace_a_desktop_entry() {
    // 覆盖项必须真的盖住桌面表里的某个键,并且查表时确实以它为准。
    let overrides = supplement_overrides();
    assert!(!overrides.is_empty());
    for (key, zh_hant, en_us, ja_jp) in overrides {
        assert!(desktop_has("en-US", key), "覆盖项不是桌面表里的键:{key:?}");
        let mut problems = Vec::new();
        check_entry(key, zh_hant, en_us, ja_jp, &mut problems);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        for (lang, value) in [("zh-Hant", *zh_hant), ("en-US", *en_us), ("ja-JP", *ja_jp)] {
            let desktop = desktop_lookup(lang, key);
            assert!(desktop.is_some_and(|text| text != value), "{lang} 的覆盖译文与桌面表相同:{key:?}");
            assert_eq!(lookup(lang, key), Some(value), "{lang} 查表应以覆盖项为准");
        }
    }
}

#[test]
fn supplement_entries_are_all_used() {
    let used: std::collections::BTreeSet<String> = audit::used_keys(&sources()).into_iter().collect();
    let unused: Vec<&str> = supplement_entries()
        .iter()
        .chain(supplement_overrides())
        .map(|entry| entry.0)
        .filter(|key| !used.contains(*key))
        .collect();
    assert!(unused.is_empty(), "补充表里这些键已无人使用,删掉或改回助手:\n{unused:?}");
}

#[test]
fn supplement_queries_report_membership() {
    assert!(supplement_has("没有可导出的文档"));
    assert!(!supplement_has("文件"), "「文件」在桌面表里,不在补充表");
    assert_eq!(desktop_lookup("en-US", "文件").as_deref(), Some("File"), "只查桌面表");
    assert_eq!(desktop_lookup("en-US", "没有可导出的文档"), None);
}
