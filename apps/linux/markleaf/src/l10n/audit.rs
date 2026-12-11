// 源码审计用的最小 Rust 词法:把库源码切成词,判断「哪个中文字面量是翻译键、哪个是
// 硬编码的界面文案」。不求完备,只求对本仓库的源码形态正确;边角情形在单测里钉住。
//
// 仅供 tests/l10n.rs 使用。集成测试链接的是库的普通构建,看不到 `#[cfg(test)]` 项,
// 所以这个模块常驻;它不引用 GTK,运行时也没有任何调用方。

use std::path::Path;

/// 源码里的一个词。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// 标识符,或 `a::b::c` 这样的路径(整链作为一个词)。
    Ident(String),
    /// 单个标点。
    Punct(char),
    /// 字符串字面量(已解码转义)。
    Str(String),
    /// 原始字符串 `r"…"`(按原样)。它承载的是 CSS、JS、模板一类的内容,不是界面文案,
    /// 角色判定时不看它。
    RawStr(String),
    /// 行号断点:每个换行产出一个,用来还原字面量所在的行。
    Newline,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 把 Rust 源码切成词。跳过注释;字符字面量与生命周期不产出词;数字不产出词;
/// 每个换行产出一个 `Newline`,用来还原行号。
pub fn tokenize(src: &str) -> Vec<Token> {
    let chars: Vec<char> = src.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            tokens.push(Token::Newline);
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if starts_with(&chars, i, "//") {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if starts_with(&chars, i, "/*") {
            i = after_block_comment(&chars, i);
        } else if is_raw_identifier(&chars, i) {
            // r#type、r#fn:原始标识符,整个成一个词。
            let (_, next) = path_or_ident(&chars, i + 2);
            tokens.push(Token::Ident(chars[i..next].iter().collect()));
            i = next;
        } else if c == 'r' && matches!(chars.get(i + 1), Some('"') | Some('#')) {
            let (value, next) = raw_string(&chars, i);
            tokens.push(Token::RawStr(value));
            i = next;
        } else if c == 'b' && chars.get(i + 1) == Some(&'"') {
            i = after_escaped_string(&chars, i + 1);
        } else if c == '"' {
            let (value, next) = decoded_string(&chars, i);
            tokens.push(Token::Str(value));
            i = next;
        } else if c == '\'' {
            i = after_char_or_lifetime(&chars, i);
        } else if c.is_ascii_digit() {
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_') {
                i += 1;
            }
        } else if is_ident_start(c) {
            let (path, next) = path_or_ident(&chars, i);
            tokens.push(Token::Ident(path));
            i = next;
        } else {
            tokens.push(Token::Punct(c));
            i += 1;
        }
    }
    tokens
}

fn starts_with(chars: &[char], at: usize, text: &str) -> bool {
    (at..).zip(text.chars()).all(|(position, expected)| chars.get(position) == Some(&expected))
}

/// `r#ident`:原始标识符,不是原始字符串。
fn is_raw_identifier(chars: &[char], at: usize) -> bool {
    chars.get(at + 1) == Some(&'#') && chars.get(at + 2).is_some_and(|c| is_ident_start(*c))
}

/// 块注释可以嵌套;返回注释之后的下标。
fn after_block_comment(chars: &[char], at: usize) -> usize {
    let mut i = at + 2;
    let mut depth = 1;
    while i < chars.len() && depth > 0 {
        if starts_with(chars, i, "/*") {
            depth += 1;
            i += 2;
        } else if starts_with(chars, i, "*/") {
            depth -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    i
}

/// 原始字符串:`r"…"`、`r#"…"#`。内容按原样取,不处理转义。
fn raw_string(chars: &[char], at: usize) -> (String, usize) {
    let mut hashes = 0;
    while chars.get(at + 1 + hashes) == Some(&'#') {
        hashes += 1;
    }
    let body_start = at + 1 + hashes + 1;
    let closing: Vec<char> = format!("\"{}", "#".repeat(hashes)).chars().collect();
    let mut i = body_start;
    while i + closing.len() <= chars.len() && chars[i..i + closing.len()] != closing[..] {
        i += 1;
    }
    (chars[body_start..i].iter().collect(), i + closing.len())
}

/// 普通字符串字面量:解码转义。`at` 指向开头的引号。
fn decoded_string(chars: &[char], at: usize) -> (String, usize) {
    let mut value = String::new();
    let mut i = at + 1;
    while i < chars.len() && chars[i] != '"' {
        if chars[i] == '\\' {
            let (decoded, next) = decode_escape(chars, i);
            value.push_str(&decoded);
            i = next;
        } else {
            value.push(chars[i]);
            i += 1;
        }
    }
    (value, i + 1)
}

/// 字节串 b"…":内容跳过(转义里的引号不算结束)。`at` 指向开头的引号。
fn after_escaped_string(chars: &[char], at: usize) -> usize {
    let mut i = at + 1;
    while i < chars.len() && chars[i] != '"' {
        i += if chars[i] == '\\' { 2 } else { 1 };
    }
    i + 1
}

/// 解码 `at` 处的反斜杠转义,返回解码结果与转义之后的下标。
fn decode_escape(chars: &[char], at: usize) -> (String, usize) {
    let escaped = chars.get(at + 1).copied().unwrap_or('\\');
    let simple = match escaped {
        'n' => Some('\n'),
        't' => Some('\t'),
        'r' => Some('\r'),
        '0' => Some('\0'),
        '\\' => Some('\\'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    };
    if let Some(c) = simple {
        return (c.to_string(), at + 2);
    }
    // \u{1F600}:花括号里是十六进制标量。
    if escaped == 'u' && chars.get(at + 2) == Some(&'{') {
        let mut i = at + 3;
        let mut hex = String::new();
        while chars.get(i).is_some_and(|c| *c != '}') {
            hex.push(chars[i]);
            i += 1;
        }
        let scalar = u32::from_str_radix(&hex, 16).unwrap_or(char::REPLACEMENT_CHARACTER as u32);
        return (char::from_u32(scalar).unwrap_or(char::REPLACEMENT_CHARACTER).to_string(), i + 1);
    }
    // \x41:两位十六进制。
    if escaped == 'x' {
        let hex: String = chars[at + 2..at + 4].iter().collect();
        let scalar = u32::from_str_radix(&hex, 16).unwrap_or(char::REPLACEMENT_CHARACTER as u32);
        return (char::from_u32(scalar).unwrap_or(char::REPLACEMENT_CHARACTER).to_string(), at + 4);
    }
    // 行续接(反斜杠加换行)与其他少见的转义:原样保留。
    (format!("\\{escaped}"), at + 2)
}

/// 单引号:字符字面量('a'、'\n'、'\u{41}')或生命周期('a、'static)。返回之后的下标。
fn after_char_or_lifetime(chars: &[char], at: usize) -> usize {
    match chars.get(at + 1) {
        Some('\\') => {
            let mut i = at + 2;
            if chars.get(i) == Some(&'u') {
                while chars.get(i).is_some_and(|c| *c != '}') {
                    i += 1;
                }
            }
            // 走到闭合引号。
            while chars.get(i).is_some_and(|c| *c != '\'') {
                i += 1;
            }
            i + 1
        }
        Some(_) if chars.get(at + 2) == Some(&'\'') => at + 3,
        _ => {
            // 生命周期:吞到标识符结束。
            let mut i = at + 1;
            while chars.get(i).is_some_and(|c| is_ident_continue(*c)) {
                i += 1;
            }
            i
        }
    }
}

/// 标识符,连同 `::` 后面的路径段合成一个词(`crate::l10n::t`)。
fn path_or_ident(chars: &[char], at: usize) -> (String, usize) {
    let mut i = at;
    while chars.get(i).is_some_and(|c| is_ident_continue(*c)) {
        i += 1;
    }
    while chars.get(i) == Some(&':') && chars.get(i + 1) == Some(&':') && chars.get(i + 2).is_some_and(|c| is_ident_start(*c)) {
        i += 2;
        while chars.get(i).is_some_and(|c| is_ident_continue(*c)) {
            i += 1;
        }
    }
    (chars[at..i].iter().collect(), i)
}

// ---- 字面量的角色 ----

/// 翻译助手:路径的最后一段是这些名字时,它的字符串实参就是翻译键。
/// 除了 l10n 模块的取词函数,还包括几个在内部取译文的薄包装(ui/menus.rs 的
/// command_item / dedicated_item / submenu、ui/sidebar.rs 的 add_item、ui/window.rs 的 make_check、
/// ui/context_menu.rs 的 tr_item/tr_submenu):它们把标签原样传下去,在函数体里经助手翻译。
/// 包装的名字要一看就是在取译文,免得同名的无关调用被误放行。
const HELPERS: [&str; 27] = [
    "tr", "trf", "t", "tf", "tr_text", "tr_fmt", "label", "format_tr", "heading_label",
    "command_item", "dedicated_item", "submenu", "add_item", "make_check", "tr_item", "tr_submenu",
    "tr_group", "tr_page", "tr_switch", "tr_combo", "tr_spin", "tr_entry", "tr_action", "tr_confirm",
    "tr_dialog", "tr_decimal_spin", "tr_font_row",
];

/// 一个含 CJK 的字符串字面量在源码里的角色。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// 翻译助手的实参:是键。
    Key,
    /// 数据表里的条目:(`("中文", "ascii")` 的元组,或 `for … in ["中文", …]` 的数组元素)。
    /// 这些键随后都经助手取译文。
    TableEntry,
    /// 日志、断言、panic 一类的开发者消息:允许原文。
    DeveloperMessage,
    /// 以协议或数据形态发给内核、写进文件的内容:允许原文。
    Protocol,
    /// 其余:硬编码的界面文案,应当走助手。
    Hardcoded,
}

/// 源码里一个含 CJK 的字符串字面量及其角色、位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CjkLiteral {
    pub value: String,
    pub file: String,
    pub line: usize,
    pub role: Role,
}

fn contains_cjk(text: &str) -> bool {
    text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3040}'..='\u{30FF}').contains(&c))
}

fn last_segment(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// `tokens[open]` 是助手调用后的 `(`;返回配对的 `)` 的下标。
/// `tokens[open]` 是一个开括号;返回配对的闭合括号的下标,找不到时返回词流长度。
/// 括号种类不区分:遇到任何闭合都减一,减到零即返回。
fn matching_close(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::Punct('(') | Token::Punct('[') | Token::Punct('{') => depth += 1,
            Token::Punct(')') | Token::Punct(']') | Token::Punct('}') => {
                // 只在 `open` 之后才可能减到零;开括号之前没有闭合可减。
                if index > open {
                    depth -= 1;
                }
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

/// `index` 处的字面量是否处在某个宏或方法调用的「消息」位置:
/// `log::warn!("…")`、`eprintln!`、`panic!`、`assert_eq!(a, "…")`、`.expect("…")`、
/// `write!(f, "…")`、`unwrap_or_else(|| panic!("…"))`。
/// `tokens[open]` 是 `(`:返回它所属调用的名字(路径的末段)。宏调用 `warn!(…)`、
/// 方法的 `.expect(…)` 都能认;前面没有名字时返回 None。
fn caller_of(tokens: &[Token], open: usize) -> Option<String> {
    let mut at = open;
    // 跳过宏的 `!` 与换行。
    while at > 0 && matches!(tokens.get(at - 1), Some(Token::Newline) | Some(Token::Punct('!'))) {
        at -= 1;
    }
    match tokens.get(at.checked_sub(1)?) {
        Some(Token::Ident(path)) => Some(last_segment(path).to_string()),
        _ => None,
    }
}

/// 开发者消息所在调用的名字:`log::warn!`、`eprintln!`、`panic!`、`assert_eq!`、
/// `.expect(…)`、`write!(f, …)`。`Malformed` 是协议错误(只进日志,不上界面)。
fn is_message_caller(name: &str) -> bool {
    matches!(name, "warn" | "info" | "debug" | "error" | "trace" | "eprintln" | "println"
        | "panic" | "unreachable" | "todo" | "unimplemented" | "assert" | "assert_eq" | "assert_ne"
        | "write" | "writeln" | "format_args" | "expect" | "panic_any" | "Malformed")
}

/// 从 `index` 向左找到最内层的、还没闭合的 `(`。向左走时闭合括号先于开括号出现,
/// 所以:遇到闭合就压栈;遇到开括号,栈顶正是它的配对就弹出(那一对已经走完),
/// 否则这个开括号正是我们身处其中的那一层。
fn enclosing_open(tokens: &[Token], index: usize) -> Option<usize> {
    enclosing(tokens, index, '(')
}

/// 同 `enclosing_open`,但可以指定要找的开括号(`(` 或 `[`)。
fn enclosing(tokens: &[Token], index: usize, wanted: char) -> Option<usize> {
    let mut stack: Vec<char> = Vec::new();
    for earlier in (0..index).rev() {
        match tokens[earlier] {
            Token::Newline => {}
            Token::Punct(c @ (')' | ']' | '}')) => stack.push(c),
            Token::Punct(c @ ('(' | '[' | '{')) => {
                let closing = match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                };
                if stack.last().is_some_and(|top| *top == closing) {
                    stack.pop();
                } else if c == wanted {
                    return Some(earlier);
                }
            }
            _ => {}
        }
    }
    None
}

/// `index` 处的字面量是否处在某个宏或方法调用的「消息」位置:
/// `log::warn!("…")`、`eprintln!`、`panic!`、`assert_eq!(a, "…")`、`.expect("…")`、
/// `write!(f, "…")`。只看最内层的调用:嵌套在 `format!` 里的翻译键仍是键。
fn is_developer_message(tokens: &[Token], index: usize) -> bool {
    enclosing_open(tokens, index)
        .and_then(|open| caller_of(tokens, open))
        .is_some_and(|name| is_message_caller(&name))
}

/// `index` 处的字面量是否在 `#[cfg(test)] mod … { … }` 之内。
fn inside_test_module(index: usize, test_modules: &[(usize, usize)]) -> bool {
    test_modules.iter().any(|(start, end)| *start <= index && index <= *end)
}

/// 找出 `#[cfg(test)] mod name { … }` 的词下标范围(含整个模块体)。
fn test_module_ranges(tokens: &[Token]) -> Vec<(usize, usize)> {
    let shape = [Token::Punct('#'), Token::Punct('['), Token::Ident("cfg".into()), Token::Punct('('),
        Token::Ident("test".into()), Token::Punct(')'), Token::Punct(']')];
    let mut ranges = Vec::new();
    // 属性之后几乎总是换行;`mod` 与名字之间也可能换行。
    let skip_newlines = |mut at: usize| {
        while matches!(tokens.get(at), Some(Token::Newline)) {
            at += 1;
        }
        at
    };
    for index in 0..tokens.len().saturating_sub(shape.len() - 1) {
        if tokens[index..index + shape.len()] != shape[..] {
            continue;
        }
        let mut at = skip_newlines(index + shape.len());
        if matches!(tokens.get(at), Some(Token::Ident(word)) if word == "pub") {
            at = skip_newlines(at + 1);
        }
        if !matches!(tokens.get(at), Some(Token::Ident(word)) if word == "mod") {
            continue;
        }
        // `mod tests;`(没有模块体)不算。
        let name = skip_newlines(at + 1);
        let brace = skip_newlines(name + 1);
        if matches!(tokens.get(name), Some(Token::Ident(_))) && matches!(tokens.get(brace), Some(Token::Punct('{'))) {
            ranges.push((index, matching_close(tokens, brace)));
        }
    }
    ranges
}

/// 给一个文件的词流里每个含 CJK 的字面量定角色。
fn classify(tokens: &[Token], file: &str) -> Vec<CjkLiteral> {
    let test_modules = test_module_ranges(tokens);
    let mut out = Vec::new();
    let mut line = 1usize;
    for (index, token) in tokens.iter().enumerate() {
        if *token == Token::Newline {
            line += 1;
            continue;
        }
        let Token::Str(value) = token else { continue };
        if !contains_cjk(value) {
            continue;
        }
        // 顺序要紧:日志与断言的实参(`warn!("[x] 失败:{}", err)`)在形态上与数据表的
        // 元组没有区别,所以先认开发者消息,再认数据表。
        let role = if inside_test_module(index, &test_modules) {
            Role::DeveloperMessage
        } else if is_key_argument(tokens, index) || is_match_arm_value(tokens, index) {
            Role::Key
        } else if is_developer_message(tokens, index) {
            Role::DeveloperMessage
        } else if is_table_entry(tokens, index) || is_array_element(tokens, index) {
            Role::TableEntry
        } else {
            Role::Hardcoded
        };
        out.push(CjkLiteral { value: value.clone(), file: file.to_string(), line, role });
    }
    out
}

/// `index` 处的字面量是不是某个翻译助手调用的实参:最内层未闭合的 `(` 属于助手。
/// `tr_text(if on { "a" } else { "b" })` 的两支都算——花括号配对后,最内层的 `(` 仍是助手的。
fn is_key_argument(tokens: &[Token], index: usize) -> bool {
    enclosing_open(tokens, index)
        .and_then(|open| caller_of(tokens, open))
        .is_some_and(|name| HELPERS.contains(&name.as_str()))
}

/// `match id { "narrow" => "窄", … }`:返回键的函数,分支的值是键(调用方再经助手取译文)。
fn is_match_arm_value(tokens: &[Token], index: usize) -> bool {
    let mut at = index;
    while at > 0 && tokens[at - 1] == Token::Newline {
        at -= 1;
    }
    // `=>` 是两个标点词。
    at >= 2 && tokens[at - 1] == Token::Punct('>') && tokens[at - 2] == Token::Punct('=')
}

/// 跳过 `index` 前后的换行词,返回下一个非换行词的下标。
fn next_token(tokens: &[Token], mut at: usize) -> usize {
    while matches!(tokens.get(at), Some(Token::Newline)) {
        at += 1;
    }
    at
}

/// 数据表的条目:`("中文", <第二项>)`,即元组的第一项,后面依次是 `,`、任意一项、`)`。
/// 形如 `("打开", "open")`、`("字符数", field("characterCount"))`。这些键随后都经助手取译文。
fn is_table_entry(tokens: &[Token], index: usize) -> bool {
    let Some(open) = tokens[..index].iter().rposition(|token| *token != Token::Newline) else {
        return false;
    };
    if tokens[open] != Token::Punct('(') {
        return false;
    }
    // 这个 `(` 必须是元组自己的,不是某次调用的括号:`add_button("取消", …)` 是把界面文案
    // 直接传给了函数,不是数据表。
    if caller_of(tokens, open).is_some() {
        return false;
    }
    let comma = next_token(tokens, index + 1);
    if !matches!(tokens.get(comma), Some(Token::Punct(','))) {
        return false;
    }
    // 第二项可以是标识符、字符串或一次调用;到配对的 `)` 为止不再含别的中文字面量。
    let second = next_token(tokens, comma + 1);
    match tokens.get(second) {
        Some(Token::Ident(_) | Token::Str(_)) => {}
        _ => return false,
    }
    let close = matching_close(tokens, open);
    let rest = &tokens[second..close.min(tokens.len())];
    // 第二项若是调用,它的实参里不该再夹中文(那说明这个元组不是键值对)。
    let cjk_after = rest.iter().skip(1).any(|token| matches!(token, Token::Str(value) if contains_cjk(value)));
    !cjk_after && close > second
}

/// `for x in ["中文", …]`:处在 `[` 之内(中间可以隔着元组的括号),且 `[` 前面
/// (跳过换行)是 `in`。
fn is_array_element(tokens: &[Token], index: usize) -> bool {
    let Some(open) = enclosing(tokens, index, '[') else {
        return false;
    };
    let before = tokens[..open].iter().rev().find(|token| **token != Token::Newline);
    matches!(before, Some(Token::Ident(word)) if word == "in")
}

// ---- 入口 ----

/// 沿 `mod` 声明,从 `lib.rs` 出发收集库源码:`(相对 src 的路径, 源码)`。
/// 不在模块树上的文件(比如编辑器留下的 `window 2.rs` 副本)不会被扫到——它们本来
/// 也不参与编译。
pub fn library_sources(lib_rs: &Path) -> Vec<(String, String)> {
    let root = lib_rs.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut files = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut queue = vec![lib_rs.to_path_buf()];
    while let Some(path) = queue.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else { continue };
        let name = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().into_owned();
        // 模块根文件(lib.rs / mod.rs)里的 `mod name;` 声明子模块。
        if path.file_name().is_some_and(|name| name == "lib.rs" || name == "mod.rs") {
            let tokens = tokenize(&source);
            for pair in tokens.windows(2) {
                if let [Token::Ident(word), Token::Ident(module)] = pair {
                    if word == "mod" && !module.contains("::") {
                        if let Some(dir) = path.parent() {
                            queue.push(dir.join(format!("{module}.rs")));
                            queue.push(dir.join(module).join("mod.rs"));
                        }
                    }
                }
            }
        }
        files.push((name, source));
    }
    files.sort();
    files
}

/// 扫描一组源码,返回每个含 CJK 的字面量及其角色。
pub fn cjk_literals(sources: &[(String, String)]) -> Vec<CjkLiteral> {
    let mut out = Vec::new();
    for (file, source) in sources {
        // 字体目录保留发布清单中的字体家族名、文件名和许可证名称。
        if file.starts_with("l10n/") || file == "fonts/catalog_generated.rs" {
            continue;
        }
        out.extend(classify(&tokenize(source), file));
    }
    out
}

/// 需要处理的硬编码界面文案:既不是键,也不属于允许原文的位置。
/// 协议文本(`insertImage` 的「路径⏎图片」)按值放行,清单在 `PROTOCOL_LITERALS`;
/// 它只应出现在 `bridge::command_payload::insert_image_text` 这一处定义里。
pub const PROTOCOL_LITERALS: [&str; 1] = ["{markdown_path}\n图片"];

pub fn hardcoded(sources: &[(String, String)]) -> Vec<CjkLiteral> {
    cjk_literals(sources)
        .into_iter()
        .filter(|literal| {
            literal.role == Role::Hardcoded && !PROTOCOL_LITERALS.contains(&literal.value.as_str())
        })
        .collect()
}

/// 源码里经翻译助手或数据表传入的全部键(去重、排序)。
pub fn used_keys(sources: &[(String, String)]) -> Vec<String> {
    let keys: std::collections::BTreeSet<String> = cjk_literals(sources)
        .into_iter()
        .filter(|literal| matches!(literal.role, Role::Key | Role::TableEntry))
        .map(|literal| literal.value)
        .collect();
    keys.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(src: &str) -> Vec<Token> {
        tokenize(src).into_iter().filter(|token| *token != Token::Newline).collect()
    }

    #[test]
    fn strings_are_decoded_and_comments_skipped() {
        let src = r##"let a = "中文\n第二行 \"引号\""; // 注释里的 "不算"
        /* 块注释 /* 可嵌套 */ 仍不算 */ let b = "end";"##;
        assert_eq!(
            values(src),
            vec![
                Token::Ident("let".into()), Token::Ident("a".into()), Token::Punct('='),
                Token::Str("中文\n第二行 \"引号\"".into()), Token::Punct(';'),
                Token::Ident("let".into()), Token::Ident("b".into()), Token::Punct('='),
                Token::Str("end".into()), Token::Punct(';'),
            ]
        );
    }

    #[test]
    fn raw_strings_keep_their_content_verbatim() {
        // 外层用两个 #,这样里面的 r#"…"# 不会被提前闭合。
        let src = r##"let css = r#"a \"b\" c"#; let s = r"\n";"##;
        assert_eq!(values(src),
            vec![Token::Ident("let".into()), Token::Ident("css".into()), Token::Punct('='),
                 // 原始字符串里的 \" 原样保留:一个反斜杠加一个引号。
                 Token::RawStr("a \\\"b\\\" c".into()), Token::Punct(';'),
                 Token::Ident("let".into()), Token::Ident("s".into()), Token::Punct('='),
                 Token::RawStr("\\n".into()), Token::Punct(';')]);
        // r#type 是原始标识符,整个成一个词(不是字符串,也不拆成 r、#、type)。
        assert_eq!(values("let r#type = 1;"),
            vec![Token::Ident("let".into()), Token::Ident("r#type".into()), Token::Punct('='), Token::Punct(';')]);
    }

    #[test]
    fn char_literals_lifetimes_and_numbers_produce_no_tokens() {
        assert_eq!(values("let c = '中'; let d = '\\n'; fn f<'a>(x: &'a str) { let e = '\\u{41}'; } let n = 1_000.5;"),
            vec![Token::Ident("let".into()), Token::Ident("c".into()), Token::Punct('='), Token::Punct(';'),
                 Token::Ident("let".into()), Token::Ident("d".into()), Token::Punct('='), Token::Punct(';'),
                 Token::Ident("fn".into()), Token::Ident("f".into()), Token::Punct('<'), Token::Punct('>'),
                 Token::Punct('('), Token::Ident("x".into()), Token::Punct(':'), Token::Punct('&'),
                 Token::Ident("str".into()), Token::Punct(')'), Token::Punct('{'),
                 Token::Ident("let".into()), Token::Ident("e".into()), Token::Punct('='), Token::Punct(';'),
                 Token::Punct('}'), Token::Ident("let".into()), Token::Ident("n".into()), Token::Punct('='),
                 Token::Punct(';')]);
    }

    #[test]
    fn paths_fold_into_one_identifier() {
        assert_eq!(values("crate::l10n::t(\"文件\")"),
            vec![Token::Ident("crate::l10n::t".into()), Token::Punct('('), Token::Str("文件".into()), Token::Punct(')')]);
        // turbofish 与关联类型不是路径:各自成词。
        assert_eq!(values("Vec::<u8>::new()")[0], Token::Ident("Vec".into()));
    }

    #[test]
    fn newlines_are_counted() {
        assert_eq!(tokenize("a\n\nb").iter().filter(|t| **t == Token::Newline).count(), 2);
    }

    // ---- 角色判定 ----

    /// 源码里各含 CJK 的字面量及其角色,按出现顺序。
    fn roles(src: &str) -> Vec<(String, Role)> {
        classify(&tokenize(src), "x.rs").into_iter().map(|literal| (literal.value, literal.role)).collect()
    }

    #[test]
    fn helper_arguments_are_keys() {
        let src = r#"
            let a = self.tr_text("文件");
            let b = tr(&lang, "打开…");
            let c = crate::l10n::t("无目标路径");
            let d = tr_fmt(&lang, "已保存 %@", &[&path]);
            let e = label(lang, "工作区");
            let f = self.tr_text(if on { "源码" } else { "可视化" });
            let g = format_tr(
                lang,
                "上: %@mm, 下: %@mm\n左: %@mm, 右: %@mm",
                &[&top, &bottom],
            );
            let h = self.tr_fmt("缩放 %d%%", &[&percent]);
            let _ = (a, b, c, d, e, f, g, h);
        "#;
        assert_eq!(roles(src), vec![
            ("文件".into(), Role::Key),
            ("打开…".into(), Role::Key),
            ("无目标路径".into(), Role::Key),
            ("已保存 %@".into(), Role::Key),
            ("工作区".into(), Role::Key),
            ("源码".into(), Role::Key),
            ("可视化".into(), Role::Key),
            ("上: %@mm, 下: %@mm\n左: %@mm, 右: %@mm".into(), Role::Key),
            ("缩放 %d%%".into(), Role::Key),
        ]);
    }

    #[test]
    fn match_arm_values_are_keys() {
        // 返回键的函数:分支的值随后由调用方经助手取译文。
        let src = r#"
            pub fn margin_preset_key(id: &str) -> &'static str {
                match id {
                    "narrow" => "窄",
                    "none" => "无",
                    _ => "标准",
                }
            }
        "#;
        assert_eq!(roles(src), vec![
            ("窄".into(), Role::Key),
            ("无".into(), Role::Key),
            ("标准".into(), Role::Key),
        ]);
    }

    #[test]
    fn thin_wrappers_that_translate_inside_count_as_helpers() {
        // menus.rs 的 command_item / dedicated_item / submenu、sidebar.rs 的 add_item、
        // window.rs 的 make_check 在函数体里经助手取译文:它们的标签实参就是键。
        let src = r#"
            command_item(&edit, lang, "撤销", "undo");
            dedicated_item(&file, lang, "保存", "save", "save");
            submenu(&edit_clip, lang, "复制为", "copyAsParent", &copy_as);
            add_item(&list, "新建文件夹", "newFolder", relative);
            let check = make_check("显示字符数", current.word_count_visible);
            let _ = check;
        "#;
        assert_eq!(roles(src), vec![
            ("撤销".into(), Role::Key),
            ("保存".into(), Role::Key),
            ("复制为".into(), Role::Key),
            ("新建文件夹".into(), Role::Key),
            ("显示字符数".into(), Role::Key),
        ]);
    }

    #[test]
    fn table_entries_and_in_arrays_are_keys() {
        let src = r#"
            for (key, command) in [("编辑", "cut"), ("拷贝", "copy")] { let _ = (key, command); }
            for title in ["始终显示", "临时显示"] { let _ = title; }
            ("上边距", "top"),
        "#;
        assert_eq!(roles(src), vec![
            ("编辑".into(), Role::TableEntry),
            ("拷贝".into(), Role::TableEntry),
            ("始终显示".into(), Role::TableEntry),
            ("临时显示".into(), Role::TableEntry),
            ("上边距".into(), Role::TableEntry),
        ]);
    }

    #[test]
    fn developer_messages_are_allowed() {
        let src = r#"
            log::warn!("[window] 无法读取 {}: {err}", path);
            eprintln!("[smoke] 已保存 {}", path);
            let table = crate::ui::shortcuts::default_table();
            let _ = table.expect("默认表内部无冲突");
            assert_eq!(a, b, "实得 {}", x);
            write!(f, "{}", crate::l10n::t("文件")).expect("写入 String 不会失败");
        "#;
        assert_eq!(roles(src), vec![
            ("[window] 无法读取 {}: {err}".into(), Role::DeveloperMessage),
            ("[smoke] 已保存 {}".into(), Role::DeveloperMessage),
            ("默认表内部无冲突".into(), Role::DeveloperMessage),
            ("实得 {}".into(), Role::DeveloperMessage),
            ("文件".into(), Role::Key),
            ("写入 String 不会失败".into(), Role::DeveloperMessage),
        ]);
    }

    #[test]
    fn ui_text_outside_helpers_is_hardcoded() {
        let src = r#"
            button.set_tooltip_text(Some("显示/隐藏侧栏"));
            dialog.add_button("取消", gtk::ResponseType::Cancel);
            self.set_status(&format!("已打开 {}", path.display()));
            let title = "文档统计";
        "#;
        assert_eq!(roles(src), vec![
            ("显示/隐藏侧栏".into(), Role::Hardcoded),
            ("取消".into(), Role::Hardcoded),
            ("已打开 {}".into(), Role::Hardcoded),
            ("文档统计".into(), Role::Hardcoded),
        ]);
    }

    #[test]
    fn test_modules_are_exempt() {
        let src = r#"
            fn helper() -> bool { true }
            #[cfg(test)]
            mod tests {
                #[test]
                fn goes_first() {
                    let label = "测试里的中文不用翻译";
                    assert!(label.len() > 0, "实得空");
                }
            }
            fn after() { let real = "真正的界面文案"; let _ = real; }
        "#;
        assert_eq!(roles(src), vec![
            ("测试里的中文不用翻译".into(), Role::DeveloperMessage),
            ("实得空".into(), Role::DeveloperMessage),
            ("真正的界面文案".into(), Role::Hardcoded),
        ]);
    }

    #[test]
    fn protocol_literals_can_be_allowlisted() {
        let sources = vec![("ui/x.rs".to_string(), "let text = format!(\"{markdown_path}\\n图片\");".to_string())];
        assert_eq!(cjk_literals(&sources)[0].role, Role::Hardcoded);
        assert!(hardcoded(&sources).is_empty(), "协议文本按值放行");
        // 只有那一个确切的值被放行;别的「…图片」字面量仍然算硬编码。
        let other = vec![("ui/x.rs".to_string(), "let text = format!(\"{name} 图片\");".to_string())];
        assert_eq!(hardcoded(&other).len(), 1);
    }

    #[test]
    fn library_sources_follow_mod_declarations() {
        let sources = library_sources(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs").as_path());
        let names: Vec<&str> = sources.iter().map(|(name, _)| name.as_str()).collect();
        assert!(names.contains(&"l10n/mod.rs"), "lib.rs 的子模块要被收集: {:?}", names);
        assert!(names.contains(&"l10n/supplement.rs") && names.contains(&"l10n/audit.rs"), "二级模块也要: {:?}", names);
        assert!(names.contains(&"ui/window.rs") && names.contains(&"bridge/protocol.rs"), "{:?}", names);
        assert!(names.contains(&"export/pdf.rs"), "mod.rs 里的声明也要: {:?}", names);
        // bin 不在模块树上;工作目录里的杂散副本也不该被扫进来。
        assert!(!names.iter().any(|name| name.starts_with("bin/") || name.contains(' ')), "{:?}", names);
    }
}
