// 四语言本地化(zh-Hans/zh-Hant/en-US/ja-JP),语义对齐 macOS L10n:
// 以简体中文原文为键,zh-Hans 直返原文,其余查表,缺键回退原文。
//
// 两张表:
// - l10n/desktop-strings.json:两端桌面共用的文案,由 apps/linux/script/gen_l10n.mjs
//   从 macOS 的 L10n.swift 提取(入库,构建时嵌入;改了 macOS 文案后跑
//   `pnpm gen:linux-l10n`)。
// - supplement.rs:Linux 专有词条,以及个别要盖掉 macOS 译文的键。
// 内核/前端文案由内核自身 L10n 承担(localizeFindBar / setLanguage)。
//
// 占位写法与 macOS 相同:%@ 与 %d 按出现顺序取参数,%% 是字面百分号。
//
// 两种取法:显式传语言(`tr` / `trf`),或按进程级语言(`t` / `tf` / `language`)。
// 进程级语言在启动时按设置设定一次,后台线程(导出、文件操作)直接用它,不必把语言
// 一路传下去。
use std::collections::HashMap;
use std::fmt;
use std::sync::{OnceLock, RwLock};

/// 源码审计(仅供 tests/l10n.rs 使用)。
pub mod audit;
mod supplement;

/// 桌面表支持的语言(zh-Hans 直接返回键本身)。
pub const TRANSLATED_LANGUAGES: [&str; 3] = ["zh-Hant", "en-US", "ja-JP"];

/// 只查桌面表(不看补充表):tests/l10n.rs 用它核对覆盖项确实改掉了桌面表的译文。
/// zh-Hans 没有桌面表条目,直接返回键本身。
pub fn desktop_lookup<'a>(language: &str, key: &'a str) -> Option<&'a str> {
    match language {
        "zh-Hans" => Some(key),
        _ => desktop_tables().get(language).and_then(|table| table.get(key)).map(String::as_str),
    }
}

/// 桌面表里某语言是否收录了这个键(不看补充表)。
pub fn desktop_has(language: &str, key: &str) -> bool {
    language != "zh-Hans" && desktop_tables().get(language).is_some_and(|table| table.contains_key(key))
}

/// Linux 补充表里是否有这个键(常规词条或覆盖项)。
pub fn supplement_has(key: &str) -> bool {
    supplement::lookup("en-US", key).is_some()
}

/// 以下两个访问器把补充表交给 tests/l10n.rs 做卫生检查:
/// `supplement_entries` 是 Linux 专有的词条,`supplement_overrides` 是有意盖掉桌面表译文的键。
pub type SupplementEntry = (&'static str, &'static str, &'static str, &'static str);

pub fn supplement_entries() -> &'static [SupplementEntry] {
    supplement::ENTRIES
}

pub fn supplement_overrides() -> &'static [SupplementEntry] {
    supplement::OVERRIDES
}

pub const SUPPORTED_LANGUAGES: &[&str] = &["zh-Hans", "zh-Hant", "en-US", "ja-JP"];

/// 未知语言与尚未设定时的回退。
const DEFAULT_LANGUAGE: &str = "zh-Hans";

const DESKTOP_STRINGS: &str = include_str!("../../l10n/desktop-strings.json");

/// 生成表的形状:`{"languages": {"zh-Hant": {键: 译文}, …}}`。
/// 键与译文按值持有:表里有带转义序列的条目(如字面的 `\n`),那种没法借用。
#[derive(serde::Deserialize)]
struct DesktopTables {
    languages: HashMap<String, HashMap<String, String>>,
}

/// 每种语言一张 `(键, 译文)` 表。首次查表时解析嵌入的 JSON,之后常驻。
type LanguageTables = HashMap<String, HashMap<String, String>>;

fn desktop_tables() -> &'static LanguageTables {
    static TABLES: OnceLock<LanguageTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let tables: DesktopTables =
            serde_json::from_str(DESKTOP_STRINGS).expect("desktop-strings.json 是合法的字符串表");
        tables.languages
    })
}

static LANGUAGE: RwLock<Option<&'static str>> = RwLock::new(None);

/// 设定进程级界面语言;不在 SUPPORTED_LANGUAGES 里的值按默认语言处理。
pub fn set_language(language: &str) {
    let known = SUPPORTED_LANGUAGES
        .iter()
        .find(|name| **name == language)
        .copied();
    *LANGUAGE.write().unwrap_or_else(|error| error.into_inner()) = known;
}

/// 当前的进程级界面语言(未设定时是 zh-Hans)。
pub fn language() -> &'static str {
    LANGUAGE
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .unwrap_or(DEFAULT_LANGUAGE)
}

/// 解析界面语言:设置显式值优先,否则按 glib locale 名映射;兜底 zh-Hans。
pub fn resolve_language(display_language: &str) -> String {
    if SUPPORTED_LANGUAGES.contains(&display_language) {
        return display_language.to_string();
    }
    for name in gtk::glib::language_names() {
        let lowered = name.to_string().to_ascii_lowercase();
        let mapped = if lowered.starts_with("zh_tw") || lowered.starts_with("zh-hant") {
            Some("zh-Hant")
        } else if lowered.starts_with("zh") {
            Some("zh-Hans")
        } else if lowered.starts_with("ja") {
            Some("ja-JP")
        } else if lowered.starts_with("en") {
            Some("en-US")
        } else {
            None
        };
        if let Some(lang) = mapped {
            return lang.to_string();
        }
    }
    DEFAULT_LANGUAGE.to_string()
}

/// 查表:补充表优先于桌面表。未知语言返回 None;已知语言缺键回退原文
/// (macOS `tables[lang]?[text] ?? text`)。
pub fn lookup<'a>(language: &str, key: &'a str) -> Option<&'a str> {
    match language {
        "zh-Hans" => Some(key),
        "zh-Hant" | "en-US" | "ja-JP" => Some(
            supplement::lookup(language, key)
                .or_else(|| desktop_tables().get(language).and_then(|table| table.get(key)).map(String::as_str))
                .unwrap_or(key),
        ),
        _ => None,
    }
}

/// 翻译;未知语言返回 None,已知语言缺键回退原文。
pub fn tr(language: &str, key: &str) -> Option<String> {
    lookup(language, key).map(str::to_string)
}

/// 该语言是否确有这一键的译文(zh-Hans 恒真;译文与原文同形也算有)。
pub fn has_entry(language: &str, key: &str) -> bool {
    match language {
        "zh-Hans" => true,
        "zh-Hant" | "en-US" | "ja-JP" => {
            supplement::lookup(language, key).is_some()
                || desktop_tables()
                    .get(language)
                    .is_some_and(|table| table.contains_key(key))
        }
        _ => false,
    }
}

/// 按进程级语言取文案(缺键回退原文)。
pub fn t(key: &str) -> String {
    lookup(language(), key).unwrap_or(key).to_string()
}

/// 带占位的词条:按给定的语言取文案并填入参数。
pub fn trf(language: &str, key: &str, args: &[&dyn fmt::Display]) -> String {
    fill_placeholders(lookup(language, key).unwrap_or(key), args)
}

/// 带占位的词条:按进程级语言。
pub fn tf(key: &str, args: &[&dyn fmt::Display]) -> String {
    fill_placeholders(lookup(language(), key).unwrap_or(key), args)
}

/// 标题级别的名称:中文用「一/二/…」,英文与日文直接用数字(对齐 macOS 的
/// `levelName`,「一级标题」/「Heading 1」)。超出 1–6 时一律用数字。
pub fn heading_level_name(language: &str, level: u8) -> String {
    const CHINESE: [&str; 6] = ["一", "二", "三", "四", "五", "六"];
    match language {
        "zh-Hans" | "zh-Hant" => CHINESE.get(usize::from(level) - 1).map(|name| (*name).to_string()),
        _ => None,
    }
    .unwrap_or_else(|| level.to_string())
}

/// 段落样式里的标题条目:按语言是「一级标题」或「Heading 1」。
pub fn heading_label(language: &str, level: u8) -> String {
    trf(language, "%@级标题", &[&heading_level_name(language, level)])
}

/// 把模板里的 %@ 与 %d 依次换成 args,%% 换成 %。参数先用完时,余下的占位原样保留;
/// 不成占位的百分号(如「100%」)也原样保留。
pub fn fill_placeholders(template: &str, args: &[&dyn fmt::Display]) -> String {
    let mut out = String::with_capacity(template.len() + args.len() * 16);
    let mut rest = template;
    let mut args = args.iter();
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        if let Some(tail) = after.strip_prefix('%') {
            // %% 是字面百分号。
            out.push_str(&rest[..=start]);
            rest = tail;
        } else if let Some(tail) = after
            .strip_prefix('@')
            .or_else(|| after.strip_prefix('d'))
        {
            // 参数已经用完时,余下的占位原样保留。
            let Some(arg) = args.next() else {
                break;
            };
            out.push_str(&rest[..start]);
            fmt::write(&mut out, format_args!("{arg}")).expect("写入 String 不会失败");
            rest = tail;
        } else {
            // 不成占位的百分号(如「100%」)原样保留。
            out.push_str(&rest[..=start]);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_take_arguments_in_order() {
        let args: [&dyn fmt::Display; 3] = [&1, &"b", &3.5];
        assert_eq!(fill_placeholders("%d-%@-%d", &args), "1-b-3.5");
        assert_eq!(fill_placeholders("%@%@", &[&"a", &"b"]), "ab");
        assert_eq!(fill_placeholders("缩放 %d%%", &[&150]), "缩放 150%");
    }

    #[test]
    fn incomplete_or_bare_percent_signs_are_kept() {
        assert_eq!(fill_placeholders("%@ / %@", &[&"a"]), "a / %@");
        assert_eq!(fill_placeholders("100% 与 %@", &[&"x"]), "100% 与 x");
        assert_eq!(fill_placeholders("尾部%", &[]), "尾部%");
        assert_eq!(fill_placeholders("", &[]), "");
        assert_eq!(fill_placeholders("无占位 %@ 之后的 %q", &[&1]), "无占位 1 之后的 %q");
    }

    #[test]
    fn unknown_process_language_falls_back_to_the_default() {
        // 各测试并行时进程级语言会互相干扰,这里只验证未知值回落为默认语言;
        // 设定已知语言的行为在 tests/l10n.rs 的单独测试里覆盖。
        set_language("xx-XX");
        assert_eq!(language(), DEFAULT_LANGUAGE);
        assert_eq!(t("文件"), "文件");
    }
}
