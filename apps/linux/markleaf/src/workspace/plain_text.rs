// 工作区卡片和搜索共享只读投影。保留原行号用于结果定位，不写回源文档。
use regex::{Captures, Regex};
use std::sync::LazyLock;

static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"^[ \t]{0,3}(?:(?:#{1,6}|>)[ \t]+|[-+*][ \t]+\[[ xX]\][ \t]+|(?:[-+*]|\d+[.)])[ \t]+|\[\^[^\]]+\]:[ \t]*)"
).unwrap()
});
static DIVIDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:=+|-+|\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?)$").unwrap()
});
static INLINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"\\([[:punct:]])|!?\[([^\]]*)\]\([^)]*\)|\[\^([^\]]+)\]|<((?:https?://|mailto:)[^>]+)>|<[^>]+>|\||`+([^`]+)`+|\*{1,3}([^*]+)\*{1,3}|_{1,3}([^_]+)_{1,3}|~~(.+?)~~|==(.+?)==|\${1,2}([^$]+)\${1,2}"
).unwrap()
});
static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(?:amp|lt|gt|quot|apos|nbsp|#(?:[0-9]+|[xX][0-9a-fA-F]+));").unwrap()
});

fn decode_entity(c: &Captures<'_>) -> String {
    let name = &c[0][1..c[0].len() - 1];
    match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        "nbsp" => " ".into(),
        _ => {
            let n = if name.starts_with("#x") || name.starts_with("#X") {
                u32::from_str_radix(&name[2..], 16)
            } else {
                name[1..].parse()
            };
            n.ok()
                .and_then(char::from_u32)
                .filter(|ch| *ch != '\0')
                .map(|ch| ch.to_string())
                .unwrap_or_else(|| c[0].to_owned())
        }
    }
}

fn strip_inline(c: &Captures<'_>) -> String {
    if let Some(part) = c.iter().skip(1).flatten().next() {
        return part.as_str().to_owned();
    }
    if c[0].starts_with('<') || &c[0] == "|" {
        " ".into()
    } else {
        String::new()
    }
}

pub(super) fn visit_lines(text: &str, markdown: bool, mut visit: impl FnMut(usize, &str) -> bool) {
    let normalized;
    let text = if text.contains('\r') {
        normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        &normalized
    } else {
        text
    };
    let mut lines = text.lines().enumerate();
    if markdown && text.lines().next().is_some_and(|s| s.trim_end() == "---") {
        let mut candidate = lines.clone();
        candidate.next();
        if candidate.any(|(_, line)| line.trim_end() == "---") {
            lines = candidate;
        }
    }
    let mut fence: Option<(char, usize)> = None;
    for (index, line) in lines {
        let mut visible = std::borrow::Cow::Borrowed(line);
        if markdown {
            let trimmed = line.trim();
            if let Some((marker, count)) = fence {
                if trimmed.len() >= count && trimmed.trim_matches(marker).is_empty() {
                    fence = None;
                    continue;
                }
            } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let marker = trimmed.chars().next().unwrap();
                fence = Some((marker, trimmed.chars().take_while(|&c| c == marker).count()));
                continue;
            } else {
                if DIVIDER.is_match(trimmed) {
                    continue;
                }
                let body = BLOCK.replace(line, "");
                visible =
                    std::borrow::Cow::Owned(INLINE.replace_all(&body, strip_inline).into_owned());
            }
        }
        let decoded = ENTITY.replace_all(&visible, decode_entity);
        let plain = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
        if !plain.is_empty() && !visit(index + 1, &plain) {
            break;
        }
    }
}
