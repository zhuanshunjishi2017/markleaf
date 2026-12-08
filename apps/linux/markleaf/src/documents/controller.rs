// DocumentController 的纯逻辑决策部分。
// 生命周期接线(bridge↔store↔recovery 的 GTK 侧编排)在窗口/标签层(M3);
// 此处沉淀可无头单测的决策:编码保留策略、恢复快照防抖。
use std::time::{Duration, Instant};

use encoding_rs::Encoding;

use super::encoding::EncodingDetection;

/// 状态栏编码菜单的选项,也是文档能保存的编码。顺序即菜单顺序(对齐 macOS 的
/// DocumentEncodingPolicy.orderedRawValues;macOS 另有带 BOM 的两个变体,Linux 由探测
/// 决定 BOM,菜单里不单列)。每项都得能被 encoding_rs 认出来。
pub const ENCODING_CHOICES: &[&str] = &["UTF-8", "UTF-16LE", "GB18030", "GBK", "GB2312", "Big5", "Shift_JIS", "US-ASCII"];

/// 保存编码决策:保留文档原编码与 BOM(默认 UTF-8 无 BOM)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodingDecision {
    pub encoding: &'static Encoding,
    pub bom: bool,
    /// 用户在状态栏菜单里选的编码名(UTF-8、US-ASCII、GB2312…)。探测得出的文档没有。
    ///
    /// encoding_rs 按 WHATWG 把几个标签并进了别的编码:`gb2312` 解析出来是 GBK,
    /// `us-ascii` 是 windows-1252。编码对象里找不回用户选的是哪个名字,所以留在这里;
    /// 界面上显示它,菜单里当前编码才勾得上。
    pub menu_label: Option<&'static str>,
    /// 用户选的是 US-ASCII。它是 windows-1252 的子集,而菜单里要的就是更窄的那个:
    /// 只许写 ASCII(€、™ 这些不算)。探测永远得不出 US-ASCII,只有菜单会置真。
    ///
    /// GB2312 没有同样收窄:GBK 是它的超集,按 GBK 写出的字节对 GB2312 文件是兼容的,
    /// 而 encoding_rs 不提供区分两者所需的码位表。
    pub ascii_only: bool,
}

impl EncodingDecision {
    /// 新文档的编码:UTF-8,不带 BOM。
    pub const fn utf8() -> Self {
        Self {
            encoding: encoding_rs::UTF_8,
            bom: false,
            menu_label: None,
            ascii_only: false,
        }
    }

    pub fn from_detection(detection: &EncodingDetection) -> Self {
        Self {
            encoding: detection.encoding,
            bom: detection.had_bom,
            menu_label: None,
            ascii_only: false,
        }
    }

    /// 状态栏菜单里选中的一个编码。`label` 必须是 [`ENCODING_CHOICES`] 里的一项:
    /// 它要原样留在文档上(界面显示、保存后还在),所以得是 `&'static str`。
    pub fn from_menu_choice(label: &'static str) -> Option<Self> {
        // 开发者消息,不是界面文案:说清是哪个名字不在菜单里。
        debug_assert!(ENCODING_CHOICES.contains(&label), "not an encoding menu choice: {label:?}");
        Some(Self {
            encoding: Encoding::for_label(label.as_bytes())?,
            bom: false,
            menu_label: Some(label),
            ascii_only: label.eq_ignore_ascii_case("US-ASCII"),
        })
    }

    /// 界面上的名字:菜单里选的就显示选的那个,探测得出的按编码对象的名字。
    pub fn display_name(&self) -> String {
        self.menu_label
            .map(|label| label.to_string())
            .unwrap_or_else(|| crate::documents::encoding::encoding_display_name(self.encoding))
    }

    /// 按这个编码重读 `bytes` 会不会乱码。
    pub fn reload_would_risk_garbling(&self, bytes: &[u8]) -> bool {
        crate::documents::encoding::reload_would_risk_garbling(bytes, self.encoding, self.ascii_only)
    }

    /// `text` 能不能原样写进这个编码。
    pub fn can_encode_losslessly(&self, text: &str) -> bool {
        crate::documents::encoding::can_encode_losslessly(text, self.encoding, self.ascii_only)
    }

    /// 按这个编码写出 `text`。
    pub fn encode(&self, text: &str) -> Vec<u8> {
        crate::documents::encoding::encode(text, self.encoding, self.bom, self.ascii_only)
    }
}

/// 恢复快照防抖:dirty 后按间隔落盘,不每 keystroke 写一次。
#[derive(Debug)]
pub struct RecoveryDebounce {
    interval: Duration,
    last_snapshot: Option<Instant>,
}

impl RecoveryDebounce {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_snapshot: None,
        }
    }

    /// dirty 变化时询问是否该落盘;落盘后调用 mark_written。
    pub fn should_snapshot(&self, now: Instant) -> bool {
        match self.last_snapshot {
            None => true,
            Some(last) => now.duration_since(last) >= self.interval,
        }
    }

    pub fn mark_written(&mut self, now: Instant) {
        self.last_snapshot = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn encoding_decision_preserves_original_encoding_and_bom() {
        // GBK 文件:保存回 GB18030(encoding_rs 的 GBK 是 GB18030 别名族)。
        let gbk: [u8; 8] = [0xD6, 0xD0, 0xCE, 0xC4, 0xB2, 0xE2, 0xCA, 0xD4];
        let detection = crate::documents::encoding::detect(&gbk);
        let decision = EncodingDecision::from_detection(&detection);
        assert!(!decision.bom);
        assert!(decision.encoding.name().contains("GB"), "实得 {}", decision.encoding.name());

        // BOM 文件:BOM 保留。
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("正文".as_bytes());
        let detection = crate::documents::encoding::detect(&bytes);
        let decision = EncodingDecision::from_detection(&detection);
        assert!(decision.bom);
        assert_eq!(decision.encoding.name(), "UTF-8");
    }

    #[test]
    fn recovery_debounce_first_immediate_then_interval() {
        let mut debounce = RecoveryDebounce::new(Duration::from_secs(3));
        let t0 = Instant::now();
        assert!(debounce.should_snapshot(t0), "首次立即落盘");
        debounce.mark_written(t0);
        assert!(!debounce.should_snapshot(t0 + Duration::from_secs(2)));
        assert!(debounce.should_snapshot(t0 + Duration::from_secs(3)));
    }
}
