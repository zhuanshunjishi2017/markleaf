// 编码检测与回写(Rust 原生,镜像 macOS DocumentEncodingPolicy 路径):
// BOM 优先 → 严格 UTF-8 校验 → chardetng 候选打分 → 有损判断。
// 红线:有损转换不产出替代成功(lossy 标志必须如实),不用 UTF-8
// 替代数据制造成功(spec §9)。
use encoding_rs::Encoding;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewLinePolicy {
    Lf,
    Crlf,
    Cr,
    Mixed,
}

impl NewLinePolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            NewLinePolicy::Lf => "LF",
            NewLinePolicy::Crlf => "CRLF",
            NewLinePolicy::Cr => "CR",
            NewLinePolicy::Mixed => "MIXED",
        }
    }
}

#[derive(Debug, Clone)]
pub struct EncodingDetection {
    pub encoding: &'static Encoding,
    pub had_bom: bool,
    pub lossy: bool,
    pub decoded: String,
}

/// 编码在界面上的名字:与状态栏菜单里的选项一一对应(对齐 macOS 的 displayName)。
/// encoding_rs 的名字全是小写的 IETF 名(gb18030、big5),直接拿去显示的话,菜单里的
/// 「GB18030」永远勾不上,顶上还会多出一行「当前值:gb18030」。菜单里没有的编码
/// (探测得出的 BE 变体等)按 IETF 名原样显示。
pub fn encoding_display_name(encoding: &'static Encoding) -> String {
    match encoding {
        e if e == encoding_rs::UTF_16LE => "UTF-16LE".to_string(),
        e if e == encoding_rs::UTF_16BE => "UTF-16BE".to_string(),
        e if e == encoding_rs::UTF_8 => "UTF-8".to_string(),
        _ => encoding.name().to_uppercase(),
    }
}

impl EncodingDetection {
    /// 编码名(协议/设置用,IETF 名称,如 UTF-8/GBK/GB18030)。
    pub fn encoding_name(&self) -> &'static str {
        self.encoding.name()
    }
}

/// 这份数据像不像没有 BOM 的 UTF-16(镜像 macOS 的 looksLikeUTF16WithoutBOM):
/// 长度是偶数,且某个字节位上的 0 多到一定程度(至少 len/8 个)——ASCII 字符在 UTF-16 里
/// 总有一半是 0。像的话返回该按哪种字节序读:LE 的字符低字节在前,0 落在奇数位;
/// BE 的 0 落在偶数位。macOS 这里一律按 LE 读;按位置定字节序能把西文的无 BOM BE 文件
/// 也读对,而 LE 文本(0 在奇数位)的结果与 macOS 相同。
///
/// 字节序不能靠「回编对不对得上」来分辨:UTF-16 的解码是双射的,按错的字节序读出来
/// 再写回去还是原来那串字节。
fn looks_like_utf16_without_bom(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let even_nuls = bytes.iter().step_by(2).filter(|byte| **byte == 0).count();
    let odd_nuls = bytes.iter().skip(1).step_by(2).filter(|byte| **byte == 0).count();
    let threshold = (bytes.len() / 8).max(1);
    if odd_nuls >= threshold && odd_nuls >= even_nuls {
        Some(encoding_rs::UTF_16LE)
    } else if even_nuls >= threshold {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// 检测字节序列的编码并解码。
/// 顺序:UTF-8/UTF-16 BOM → 无 BOM 的 UTF-16 → 严格 UTF-8 → chardetng 候选(无损校验)
/// → Latin-1 兜底(lossy)。
pub fn detect(bytes: &[u8]) -> EncodingDetection {
    // 1) BOM 优先(镜像 macOS DocumentEncodingPolicy)。
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let (decoded, _, had_errors) = encoding_rs::UTF_8.decode(&bytes[3..]);
        return EncodingDetection {
            encoding: encoding_rs::UTF_8,
            had_bom: true,
            lossy: had_errors,
            decoded: decoded.into_owned(),
        };
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, had_errors) = encoding_rs::UTF_16LE.decode(bytes);
        return EncodingDetection {
            encoding: encoding_rs::UTF_16LE,
            had_bom: true,
            lossy: had_errors,
            decoded: decoded.into_owned(),
        };
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, had_errors) = encoding_rs::UTF_16BE.decode(bytes);
        return EncodingDetection {
            encoding: encoding_rs::UTF_16BE,
            had_bom: true,
            lossy: had_errors,
            decoded: decoded.into_owned(),
        };
    }

    // 2) 没有 BOM 的 UTF-16(镜像 macOS 的 looksLikeUTF16WithoutBOM):ASCII 文字在 UTF-16 里
    //    每两个字节就有一个 0。不认它的话,「转换并保存」写出的 UTF-16 文件下次打开会被当成
    //    windows-1252,满屏乱码。认出来之后仍要过一遍乱码风险校验(回编得对得上原字节)。
    //    放在 UTF-8 之前:含 NUL 的数据不是 UTF-8 文本。
    if let Some(encoding) = looks_like_utf16_without_bom(bytes) {
        if !reload_would_risk_garbling(bytes, encoding, false) {
            let (decoded, _, _) = encoding.decode(bytes);
            return EncodingDetection {
                encoding,
                had_bom: false,
                lossy: false,
                decoded: decoded.into_owned(),
            };
        }
    }

    // 3) 严格 UTF-8(替换错误即非 UTF-8)。
    if let Ok(text) = std::str::from_utf8(bytes) {
        return EncodingDetection {
            encoding: encoding_rs::UTF_8,
            had_bom: false,
            lossy: false,
            decoded: text.to_string(),
        };
    }

    // 4) chardetng 候选探测:解码后逐字节回编,无损才接受。
    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(bytes, true);
    let encoding = detector.guess(None, true);
    let (decoded, _, had_errors) = encoding.decode(bytes);
    if !had_errors {
        // 无损校验:回编必须逐字节还原(GBK ↔ UTF-8 往返歧义防护)。
        let (re_encoded, _, _) = encoding.encode(&decoded);
        if re_encoded.as_ref() == bytes {
            return EncodingDetection {
                encoding,
                had_bom: false,
                lossy: false,
                decoded: decoded.into_owned(),
            };
        }
    }

    // 5) 兜底:Latin-1 逐字节映射(必然"成功"),如实标记 lossy。
    let (decoded, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
    EncodingDetection {
        encoding: encoding_rs::WINDOWS_1252,
        had_bom: false,
        lossy: true,
        decoded: decoded.into_owned(),
    }
}

/// 按编码回写(可选 BOM)。
/// encoding_rs 不提供 UTF-16 编码器(encode 会静默回退 UTF-8),
/// UTF-16LE/BE 在此自行产出 code unit 字节——否则 UTF-16 文档保存即损坏。
///
/// `ascii_only`:用户在菜单里选的是 US-ASCII(见
/// [`crate::documents::controller::EncodingDecision`])。encoding_rs 没有独立的 ASCII
/// 编码对象,把它并进了 windows-1252;这里自己逐字节写,只收 ASCII 范围内的字节。
/// 超出范围的字符由调用方先用 [`can_encode_losslessly`] 拦住。
pub fn encode(text: &str, encoding: &'static Encoding, bom: bool, ascii_only: bool) -> Vec<u8> {
    if ascii_only {
        return text.bytes().filter(|byte| *byte < 0x80).collect();
    }
    let mut bytes = Vec::new();
    if encoding == encoding_rs::UTF_16LE {
        if bom {
            bytes.extend_from_slice(&[0xFF, 0xFE]);
        }
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        return bytes;
    }
    if encoding == encoding_rs::UTF_16BE {
        if bom {
            bytes.extend_from_slice(&[0xFE, 0xFF]);
        }
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        return bytes;
    }
    if bom && encoding == encoding_rs::UTF_8 {
        bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    let (encoded, _, _) = encoding.encode(text);
    bytes.extend_from_slice(&encoded);
    bytes
}

/// 检测换行策略(镜像 DocumentNewLinePolicy:混合在明确选择前保持)。
pub fn detect_newline(text: &str) -> NewLinePolicy {
    let has_crlf = text.contains("\r\n");
    let has_lone_lf = text.replace("\r\n", "").contains('\n');
    let has_cr = text.replace("\r\n", "").contains('\r');
    match (has_crlf, has_lone_lf, has_cr) {
        (true, false, false) => NewLinePolicy::Crlf,
        (false, true, false) => NewLinePolicy::Lf,
        (false, false, true) => NewLinePolicy::Cr,
        (false, false, false) => NewLinePolicy::Lf,
        _ => NewLinePolicy::Mixed,
    }
}

/// 按策略统一换行;Mixed 原样返回。
pub fn apply_newline(text: &str, policy: NewLinePolicy) -> String {
    match policy {
        NewLinePolicy::Mixed => text.to_string(),
        NewLinePolicy::Lf => text.replace("\r\n", "\n").replace('\r', "\n"),
        NewLinePolicy::Crlf => apply_newline(text, NewLinePolicy::Lf)
            .split('\n')
            .collect::<Vec<_>>()
            .join("\r\n"),
        NewLinePolicy::Cr => apply_newline(text, NewLinePolicy::Lf).replace('\n', "\r"),
    }
}

/// 丢掉 BOM(对齐 macOS 的 normalizedBytes:UTF-8/UTF-16 的文件头不参与字节比较)。
fn without_bom<'a>(bytes: &'a [u8], encoding: &'static Encoding) -> &'a [u8] {
    if encoding == encoding_rs::UTF_8 && bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else if (encoding == encoding_rs::UTF_16LE || encoding == encoding_rs::UTF_16BE)
        && (bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]))
    {
        &bytes[2..]
    } else {
        bytes
    }
}

/// 按这个编码重读这份磁盘数据会不会乱码(镜像 macOS reloadWouldRiskGarbling):解不出、
/// 解出替换字符、或解出来的文字按同一编码写回去与原字节对不上(不计 BOM)。
/// 文字对得上不代表字节对得上:Big5、Shift_JIS 里都有不少字节串解得出字、回编却是另一串
/// (穷举两字节输入实测:Big5 3943 个,Shift_JIS 2280 个)。
///
/// 回编必须走本模块的 [`encode`]:encoding_rs 不提供 UTF-16 编码器,它的 `encode` 对 UTF-16
/// 静默回退成 UTF-8——直接用它的话,按 UTF-16 重读任何文件都会被误报。
pub fn reload_would_risk_garbling(bytes: &[u8], encoding: &'static Encoding, ascii_only: bool) -> bool {
    // 按 US-ASCII 读:出现一个非 ASCII 字节就是风险(交给 windows-1252 会读成别的字符)。
    if ascii_only {
        return bytes.iter().any(|byte| *byte >= 0x80);
    }
    let (decoded, _, had_errors) = encoding.decode(bytes);
    if had_errors || decoded.contains('\u{FFFD}') {
        return true;
    }
    let re_encoded = encode(&decoded, encoding, false, false);
    without_bom(re_encoded.as_slice(), encoding) != without_bom(bytes, encoding)
}

/// 这段文字能不能原样写进这个编码。
///
/// encoding_rs 遇到目标编码表示不了的字符不报错,而是悄悄换成数字字符引用(😀 在 GBK 里
/// 变成 &#128512;)——含 emoji 的内容转成 GBK,文件里会多出原文没有的一串字符。
/// 「转换并保存为此编码」之前先问这里,写不进去就告诉用户
/// (对齐 macOS 的「当前内容无法无损转换为 %@。」)。判法是写一遍再读回来,与原文字节无关地一致:
/// UTF-16 能表示一切,所以总是可以。
pub fn can_encode_losslessly(text: &str, encoding: &'static Encoding, ascii_only: bool) -> bool {
    // 选的是 US-ASCII:只有纯 ASCII 的内容写得进去(windows-1252 还能表示 € 之类,不算)。
    if ascii_only {
        return text.is_ascii();
    }
    if encoding == encoding_rs::UTF_8 || encoding == encoding_rs::UTF_16LE || encoding == encoding_rs::UTF_16BE {
        return true;
    }
    // encode 的第三个值是「有没有字符被替换掉」,decode 的第三个值是「有没有解不出来的字节」。
    let (encoded, _, replaced) = encoding.encode(text);
    let (decoded, _, had_errors) = encoding.decode(&encoded);
    !replaced && !had_errors && decoded == text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::controller::EncodingDecision;

    fn encoding(name: &str) -> &'static Encoding {
        Encoding::for_label(name.as_bytes()).expect("认识的编码名")
    }

    #[test]
    fn utf8_round_trips_anything() {
        let text = "中文、日本語、English 😀";
        let bytes = encode(text, encoding_rs::UTF_8, false, false);
        assert_eq!(bytes, text.as_bytes());
        assert!(can_encode_losslessly(text, encoding_rs::UTF_8, false));
    }

    #[test]
    fn utf16_is_written_as_code_units_with_an_optional_bom() {
        let text = "A中";
        // UTF-16LE:A = 0x0041,中 = 0x4E2D。
        assert_eq!(encode(text, encoding_rs::UTF_16LE, false, false), vec![0x41, 0x00, 0x2D, 0x4E]);
        assert_eq!(encode(text, encoding_rs::UTF_16BE, false, false), vec![0x00, 0x41, 0x4E, 0x2D]);
        // BOM 在最前面:LE 是 FF FE,BE 是 FE FF。
        assert_eq!(encode(text, encoding_rs::UTF_16LE, true, false)[..2], [0xFF, 0xFE]);
        assert_eq!(encode(text, encoding_rs::UTF_16BE, true, false)[..2], [0xFE, 0xFF]);
        assert!(can_encode_losslessly(text, encoding_rs::UTF_16LE, false), "UTF-16 能表示一切");
        assert!(can_encode_losslessly("😀", encoding_rs::UTF_16BE, false), "增补平面字符也算");
    }

    #[test]
    fn gbk_takes_chinese_but_not_emoji() {
        let gbk = encoding("gbk");
        assert!(can_encode_losslessly("中文", gbk, false));
        // emoji 在 GBK 里没有。encoding_rs 的第三个返回值会标出这件事,
        // 但 encode 一路把它丢掉了——现有的保存路径收不到这个信号。
        let (encoded, _, replaced) = gbk.encode("中文 😀");
        assert!(replaced, "编码器知道有字符写不进去");
        // 写不进去的字符被换成了数字字符引用(&#128512; 是 😀 的码点):文件里多出一串
        // 原文没有的字符,读回来自然对不上。
        assert!(encoded.ends_with(b"&#128512;"), "实际写出的字节:{encoded:?}");
        assert!(!can_encode_losslessly("中文 😀", gbk, false), "无损检查得认出它写不进去");
    }

    #[test]
    fn utf16_without_a_bom_is_recognised() {
        // 「转换并保存」写出的 UTF-16 不带 BOM:不认它的话,自己存的文件下次打开就是乱码
        // (被当成 windows-1252)。这是条回归防护。
        let text = "第一段正文。\n\n第二段正文。\n";
        for encoding in [encoding_rs::UTF_16LE, encoding_rs::UTF_16BE] {
            let bytes = encode(text, encoding, false, false);
            let found = detect(&bytes);
            assert_eq!(found.encoding, encoding, "无 BOM 的 {} 应被认出来,实得 {}({:?})", encoding.name(), found.encoding.name(), found.decoded);
            assert!(!found.had_bom && !found.lossy);
            assert_eq!(found.decoded, text);
            // 再存回去,字节不变。
            assert_eq!(EncodingDecision::from_detection(&found).encode(&found.decoded), bytes);
        }
        // 纯英文的 UTF-16 同样认得出(ASCII 在 UTF-16 里每个字符都带一个 0)。
        let bytes = encode("plain english text\n", encoding_rs::UTF_16LE, false, false);
        assert_eq!(detect(&bytes).encoding, encoding_rs::UTF_16LE);
        // 带 BOM 的照旧按 BOM 走。
        let bytes = encode(text, encoding_rs::UTF_16BE, true, false);
        let found = detect(&bytes);
        assert!(found.had_bom && found.encoding == encoding_rs::UTF_16BE);
    }

    #[test]
    fn the_byte_order_of_bom_less_utf16_follows_where_the_zeros_are() {
        // 纯中文的 UTF-16 几乎没有 0(汉字两个字节都非零),靠换行符的高字节认:
        // LE 里 0 在奇数位。按 BE 读同样能「回编对得上」,所以字节序只能看 0 的位置。
        let text = "第一段正文。\n\n第二段正文。\n";
        let le = encode(text, encoding_rs::UTF_16LE, false, false);
        assert_eq!(looks_like_utf16_without_bom(&le), Some(encoding_rs::UTF_16LE));
        // 西文的无 BOM BE:0 在偶数位。macOS 这里一律按 LE 读(会读出乱码),Linux 读对。
        let be = encode("plain english text\n", encoding_rs::UTF_16BE, false, false);
        assert_eq!(looks_like_utf16_without_bom(&be), Some(encoding_rs::UTF_16BE));
        assert_eq!(detect(&be).decoded, "plain english text\n");
        // 对应的反方向:同一段西文的 LE。
        let le = encode("plain english text\n", encoding_rs::UTF_16LE, false, false);
        assert_eq!(looks_like_utf16_without_bom(&le), Some(encoding_rs::UTF_16LE));
    }

    #[test]
    fn utf16_heuristic_leaves_other_files_alone() {
        // UTF-8 文本里没有 NUL:不受影响。
        let text = "第一段正文。\n\n第二段正文。\n";
        assert_eq!(detect(text.as_bytes()).encoding, encoding_rs::UTF_8);
        assert_eq!(detect(b"plain english text\n").encoding, encoding_rs::UTF_8);
        // GBK 文件:高字节很多,但没有 NUL。
        let gbk = encoding("gbk");
        let bytes = encode(text, gbk, false, false);
        assert_eq!(detect(&bytes).encoding, gbk);
        // 长度是奇数的不考虑。
        assert!(looks_like_utf16_without_bom(&[0x41, 0x00, 0x42]).is_none());
        // 太短的不考虑。
        assert!(looks_like_utf16_without_bom(&[0x41, 0x00]).is_none());
        // 像 UTF-16、却过不了乱码校验的(孤立的半个代理对):不当成 UTF-16。
        let junk = [0x00u8, 0xD8, 0x00, 0x00, 0x41, 0x00, 0x42, 0x00];
        let found = detect(&junk);
        assert_ne!(found.encoding, encoding_rs::UTF_16LE, "解不干净就不该按 UTF-16 读");
    }

    #[test]
    fn a_bom_is_written_only_when_asked_for() {
        let bytes = encode("x", encoding_rs::UTF_8, true, false);
        assert_eq!(bytes, vec![0xEF, 0xBB, 0xBF, b'x']);
        assert_eq!(encode("x", encoding_rs::UTF_8, false, false), vec![b'x']);
    }

    #[test]
    fn reopening_risk_is_judged_by_bytes_not_just_text() {
        // Big5:有的字节串解得出字、没有替换字符,回编却不是原来的字节——只看文字发现不了。
        let big5 = encoding("big5");
        let (decoded, _, had_errors) = big5.decode(&[0xC8, 0x79]);
        assert!(!had_errors && !decoded.contains('\u{FFFD}'), "Big5 能解出:{decoded:?}");
        assert!(!reload_would_risk_garbling(&encode(&decoded, big5, false, false), big5, false), "自己写出去的字节按同一编码读没有风险");

        // 自己写出去的 GBK 再按 GBK 读:没有风险。
        assert!(!reload_would_risk_garbling(&encode("中文", encoding("gbk"), false, false), encoding("gbk"), false));
        // 解不出、解出替换字符:就是风险。整段 UTF-8 的中文按 GBK 读会解出替换字符。
        assert!(reload_would_risk_garbling("第一段正文。\n".as_bytes(), encoding("gbk"), false));
        assert!(reload_would_risk_garbling(&[0xFF, 0x00, 0xD8], encoding_rs::UTF_8, false));
        assert!(reload_would_risk_garbling(&[0x00, 0xD8], encoding_rs::UTF_16LE, false), "孤立的半个代理对");
        // 文件头不参与比较:带 BOM 的 UTF-8 按 UTF-8 读没有风险。
        let with_bom = [b"\xEF\xBB\xBF".as_slice(), "中文".as_bytes()].concat();
        assert!(!reload_would_risk_garbling(&with_bom, encoding_rs::UTF_8, false));
    }

    #[test]
    fn utf16_files_reopen_cleanly_in_utf16() {
        // 这条防的是回归:encoding_rs 的 encode 对 UTF-16 静默回退成 UTF-8,
        // 早期版本直接拿它回编,按 UTF-16 重读任何文件都被误报乱码。
        let text = "A中文😀";
        for encoding in [encoding_rs::UTF_16LE, encoding_rs::UTF_16BE] {
            for bom in [false, true] {
                let bytes = encode(text, encoding, bom, false);
                assert!(!reload_would_risk_garbling(&bytes, encoding, false), "{} bom={bom}:按 UTF-16 读自己写出的文件不该报乱码", encoding.name());
                assert!(can_encode_losslessly(text, encoding, false));
            }
        }
        // 真按 UTF-8 写的文件拿到 UTF-16LE 下读:是风险。
        assert!(reload_would_risk_garbling("A中文😀".as_bytes(), encoding_rs::UTF_16LE, false));
    }

    #[test]
    fn us_ascii_is_narrower_than_the_windows_1252_it_is_implemented_as() {
        // encoding_rs 没有独立的 ASCII 编码对象:菜单里的 US-ASCII 解析出来是 windows-1252。
        let ascii = encoding("us-ascii");
        assert_eq!(ascii, encoding_rs::WINDOWS_1252);
        // 不带标志时它是 windows-1252:€ 写得进去。
        assert!(can_encode_losslessly("€", ascii, false));
        // 带 ASCII 标志时只有纯 ASCII 写得进去。
        assert!(can_encode_losslessly("plain text\n", ascii, true));
        assert!(!can_encode_losslessly("€", ascii, true));
        assert!(!can_encode_losslessly("中文 😀", ascii, true), "emoji 在 ASCII 里当然没有");
        assert_eq!(encode("plain text\n", ascii, false, true), b"plain text\n".to_vec());
        // 按 US-ASCII 读:出现一个非 ASCII 字节就是风险。
        assert!(!reload_would_risk_garbling(b"plain text", ascii, true));
        assert!(reload_would_risk_garbling("€".as_bytes(), ascii, true));
    }

    #[test]
    fn display_names_match_the_status_bar_menu() {
        // 菜单里的选项就是这一串,显示名必须与之一致,当前编码才勾得上。
        use crate::documents::controller::{EncodingDecision, ENCODING_CHOICES};
        assert_eq!(ENCODING_CHOICES.len(), 8, "改菜单时同步改这条单测的其余断言");
        for name in ENCODING_CHOICES {
            let chosen = EncodingDecision::from_menu_choice(name).unwrap_or_else(|| panic!("菜单里的编码名都该认识:{name}"));
            assert_eq!(chosen.display_name(), *name, "菜单项 {name}");
        }
        // encoding_rs 把 gb2312 并进了 GBK:选 GB2312,写盘按 GBK,界面上仍叫 GB2312。
        let gb2312 = EncodingDecision::from_menu_choice("GB2312").expect("GB2312");
        assert_eq!(gb2312.encoding, encoding("gbk"));
        assert!(!gb2312.ascii_only, "GBK 是 GB2312 的超集,不收窄");
        assert!(gb2312.can_encode_losslessly("中文"));
        // 选 US-ASCII:对象是 windows-1252,但行为收窄到 ASCII,界面上叫 US-ASCII。
        let ascii = EncodingDecision::from_menu_choice("US-ASCII").expect("US-ASCII");
        assert_eq!(ascii.encoding, encoding_rs::WINDOWS_1252);
        assert!(ascii.ascii_only);
        assert!(!ascii.can_encode_losslessly("€"));
        // 探测得出的文档没有菜单名:按编码对象的名字显示。
        let detected = EncodingDecision::from_detection(&detect("中".as_bytes()));
        assert_eq!(detected.display_name(), "UTF-8");
        assert_eq!(detected.menu_label, None);
        // 探测得出的、菜单里没有的编码按 IETF 名显示。
        let detected = crate::documents::controller::EncodingDecision::from_detection(&detect("中".as_bytes()));
        assert_eq!(detected.display_name(), "UTF-8");
    }
}
