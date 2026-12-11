// 查找替换的纯逻辑:内核载荷格式与结果解析。
// 内核约定(editor-web/main.ts):查找 `query\tcase\twhole`,替换 `query\treplace\tcase\twhole`;
// 回包 findResult { current, total },全部替换时另有 replaced。布尔用 1/0。
use serde_json::Value;

pub fn find_text(query: &str, case_sensitive: bool, whole_word: bool) -> String {
    format!("{query}\t{}\t{}", bool_flag(case_sensitive), bool_flag(whole_word))
}

pub fn replace_text(query: &str, replacement: &str, case_sensitive: bool, whole_word: bool) -> String {
    format!(
        "{query}\t{replacement}\t{}\t{}",
        bool_flag(case_sensitive),
        bool_flag(whole_word)
    )
}

fn bool_flag(value: bool) -> u8 {
    u8::from(value)
}

/// 「当前 / 总数」;没有匹配时返回 None(标签清空)。
pub fn find_result(payload: Option<&Value>) -> Option<(u64, u64)> {
    let payload = payload?;
    let current = payload.get("current").and_then(Value::as_u64)?;
    let total = payload.get("total").and_then(Value::as_u64)?;
    (total > 0).then_some((current, total))
}

/// 只读文档不能替换;其余情况只要有查询词就能点。
pub fn replace_enabled(read_only: bool, query: &str) -> bool {
    !read_only && !query.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_payload_matches_the_kernel_contract() {
        assert_eq!(find_text("abc", false, false), "abc\t0\t0");
        assert_eq!(find_text("abc", true, false), "abc\t1\t0");
        assert_eq!(find_text("abc", false, true), "abc\t0\t1");
        assert_eq!(find_text("abc", true, true), "abc\t1\t1");
        // 查询词里允许制表符以外的任何字符;制表符本身由内核按分隔符切开,调用方不应传。
        assert_eq!(find_text("a b", false, false), "a b\t0\t0");
    }

    #[test]
    fn replace_payload_puts_the_replacement_second() {
        assert_eq!(replace_text("old", "new", false, true), "old\tnew\t0\t1");
        assert_eq!(replace_text("x", "", true, false), "x\t\t1\t0");
    }

    #[test]
    fn find_result_needs_both_numbers_and_a_positive_total() {
        assert_eq!(find_result(Some(&serde_json::json!({"current": 2, "total": 5}))), Some((2, 5)));
        assert_eq!(find_result(Some(&serde_json::json!({"current": 0, "total": 0}))), None);
        assert_eq!(find_result(Some(&serde_json::json!({"current": 1}))), None);
        assert_eq!(find_result(None), None);
    }

    #[test]
    fn replacement_is_blocked_only_by_read_only_or_an_empty_query() {
        assert!(replace_enabled(false, "x"));
        assert!(!replace_enabled(false, ""));
        assert!(!replace_enabled(true, "x"));
    }
}
