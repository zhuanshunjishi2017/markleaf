// 剪贴板命令的决策:复制选区的哪一种文本、粘贴时发给内核哪条命令、内核的回包对应哪句提示。
// 对齐 macOS(EditorPastePolicy.swift 与 EditorSession+Clipboard.swift 的 copySelectionAs /
// handlePasteResult)。只做决定,不碰 GDK;读写系统剪贴板的接线在 ui::window。
// 例外是末尾的 read_clipboard:它给异步的剪贴板读取加上限时间,要上主循环。
use serde_json::{json, Value};

/// 复制选区的几种格式(「拷贝」「拷贝为」子菜单与剪切)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMode {
    /// 「拷贝」:纯文本与 HTML 一起写,粘贴到别的应用时保留格式。
    Formatted,
    Markdown,
    PlainText,
    /// HTML 源码,作为纯文本复制。
    Html,
}

/// 内核导出的选区(selectionExport 的 text / markdown / html)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionExport {
    pub text: String,
    pub markdown: String,
    pub html: String,
}

impl SelectionExport {
    /// 从 selectionExport 的载荷解析;缺的字段当作空串(与 macOS 一致)。
    pub fn from_payload(payload: Option<&Value>) -> Self {
        let field = |name: &str| payload.and_then(|payload| payload.get(name)).and_then(Value::as_str).unwrap_or_default().to_string();
        Self {
            text: field("text"),
            markdown: field("markdown"),
            html: field("html"),
        }
    }
}

/// 要写进系统剪贴板的内容。`html` 是与 `text` 并列的富文本(text/html),只有「拷贝」带。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyContent {
    pub text: String,
    pub html: Option<String>,
}

/// 复制内容:在导出的三种文本里取对应的一种。选区为空时返回 None;「拷贝」只要 HTML
/// 非空也算有内容(整张表格的纯文本可能是空的)。
pub fn copy_content(mode: CopyMode, export: &SelectionExport) -> Option<CopyContent> {
    let text = match mode {
        CopyMode::Markdown => &export.markdown,
        CopyMode::Html => &export.html,
        CopyMode::Formatted | CopyMode::PlainText => &export.text,
    };
    let has_html = mode == CopyMode::Formatted && !export.html.is_empty();
    if text.is_empty() && !has_html {
        return None;
    }
    Some(CopyContent {
        text: text.clone(),
        html: has_html.then(|| export.html.clone()),
    })
}

/// 读剪贴板之前由它声明的格式得出的事实。优先级:文件 > 位图 > 文本或 HTML(两端一致:
/// 从文件管理器复制的图片文件优先,位图其次,都带着的文本排最后)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClipboardKinds {
    pub files: bool,
    pub bitmap: bool,
    pub text: bool,
    pub html: bool,
}

impl ClipboardKinds {
    /// 菜单置灰用(对齐 macOS clipboardHasContent):文件、图片、文本或 HTML 都算有内容。
    pub fn has_content(self) -> bool {
        self.files || self.bitmap || self.text || self.html
    }
}

/// 一条粘贴命令:内核 `command` 消息的载荷是 `{command, text?, html?}`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteCommand {
    pub command: &'static str,
    pub text: Option<String>,
    pub html: Option<String>,
}

impl PasteCommand {
    /// 发给内核的 command 消息载荷。
    pub fn payload(&self) -> Value {
        let mut payload = json!({ "command": self.command });
        if let Some(text) = &self.text {
            payload["text"] = json!(text);
        }
        if let Some(html) = &self.html {
            payload["html"] = json!(html);
        }
        payload
    }

    /// 带了 HTML:内核可能按富文本粘贴。
    pub fn requests_formatted(&self) -> bool {
        self.html.is_some()
    }
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// 粘贴命令。源码模式只取纯文本、按字面插入;可视模式有 HTML 时把文本与 HTML 一起交给内核
/// (内核自己决定用哪个),只有文本时按 Markdown 解析。剪贴板里既没有文本也没有 HTML 时返回 None。
///
/// 「粘贴为纯文本」也是它:只读纯文本再调用,可视模式仍按 Markdown 解析(与两端一致)。
pub fn paste_command(source_mode: bool, plain_text: Option<&str>, html: Option<&str>) -> Option<PasteCommand> {
    let text = non_empty(plain_text);
    let rich_html = if source_mode { None } else { non_empty(html) };
    if source_mode {
        return text.map(|text| PasteCommand { command: "pasteText", text: Some(text.to_string()), html: None });
    }
    if text.is_none() && rich_html.is_none() {
        return None;
    }
    Some(match rich_html {
        None => PasteCommand { command: "pasteMarkdown", text: text.map(str::to_string), html: None },
        Some(html) => PasteCommand { command: "pasteClipboard", text: text.map(str::to_string), html: Some(html.to_string()) },
    })
}

/// 内核对粘贴命令的回包(commandResult 的 success / outcome / error)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandReply {
    pub success: bool,
    pub outcome: Option<String>,
    pub error: Option<String>,
}

impl CommandReply {
    /// 从 commandResult 的载荷解析;载荷不是对象时算失败。
    pub fn from_payload(payload: Option<&Value>) -> Self {
        let field = |name: &str| {
            payload
                .and_then(|payload| payload.get(name))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        Self {
            success: payload.and_then(|payload| payload.get("success")).and_then(Value::as_bool).unwrap_or(false),
            outcome: field("outcome"),
            error: field("error"),
        }
    }
}

/// 粘贴命令的回包对应的状态栏提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteStatus {
    /// 内核拒收。
    Failed,
    /// 已粘贴 Markdown
    Markdown,
    /// 已粘贴 Markdown，并转换了不兼容的格式
    Normalized,
    /// 已作为纯文本粘贴：(内核给出的原因)
    PlainTextWithReason(String),
    /// Markdown 格式不兼容，已作为纯文本粘贴
    PlainTextFallback,
    /// 已粘贴格式化内容
    Formatted,
    /// 已粘贴纯文本
    PlainText,
}

/// 回包 → 提示。`source_mode` 与 `requests_formatted` 取自发命令那一刻的状态:
/// 源码模式下按字面插入是常态,不报「已作为纯文本粘贴」;回包没有说明结果时,
/// 带了 HTML 的按格式化内容报,其余按纯文本报(与 macOS handlePasteResult 一致)。
pub fn paste_status(reply: &CommandReply, source_mode: bool, requests_formatted: bool) -> PasteStatus {
    if !reply.success {
        return PasteStatus::Failed;
    }
    match reply.outcome.as_deref() {
        Some("markdown") => PasteStatus::Markdown,
        Some("normalized") => PasteStatus::Normalized,
        Some("plainText") if !source_mode => match &reply.error {
            Some(error) if !error.trim().is_empty() => PasteStatus::PlainTextWithReason(error.clone()),
            _ => PasteStatus::PlainTextFallback,
        },
        Some("formatted") => PasteStatus::Formatted,
        _ if requests_formatted => PasteStatus::Formatted,
        _ => PasteStatus::PlainText,
    }
}

/// 一次剪贴板读取的结果:读到的内容(剪贴板里没有这种格式、或者读不出时为 None),
/// 或者等到上限也没等到。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardRead<T> {
    Read(Option<T>),
    TimedOut,
}

/// 剪贴板读取最多等多久(与等内核回包的上限一致)。
pub const CLIPBOARD_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// 发起一次异步的剪贴板读取 `read`,把结果交给 `next`,最多等 [`CLIPBOARD_READ_TIMEOUT`]。
///
/// GDK 的读取没有超时:剪贴板的主人不回应时会一直等下去,「粘贴」就没有下文。这里到点
/// 就按等不到交付;之后读取才回来也不再交付——一次粘贴只能有一个结果。
pub fn read_clipboard<T: 'static>(
    read: impl FnOnce(Box<dyn FnOnce(Option<T>) + 'static>),
    next: impl FnOnce(ClipboardRead<T>) + 'static,
) {
    read_clipboard_within(CLIPBOARD_READ_TIMEOUT, read, next)
}

/// 同 [`read_clipboard`],等多久由调用方定(测试用短的)。在当前线程的主循环上计时。
pub fn read_clipboard_within<T: 'static>(
    wait: std::time::Duration,
    read: impl FnOnce(Box<dyn FnOnce(Option<T>) + 'static>),
    next: impl FnOnce(ClipboardRead<T>) + 'static,
) {
    use std::cell::Cell;
    use std::rc::Rc;

    // 交付只发生一次:读取与超时谁先到谁交付,并把这里取空。
    let next = Rc::new(Cell::new(Some(next)));
    read({
        let next = next.clone();
        Box::new(move |value| {
            if let Some(next) = next.take() {
                next(ClipboardRead::Read(value));
            }
        })
    });
    gtk::glib::timeout_add_local_once(wait, move || {
        if let Some(next) = next.take() {
            next(ClipboardRead::TimedOut);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    /// 在自己的主循环上跑一次读取,收下这期间的全部交付(跑得比上限长,晚到的也收得到)。
    ///
    /// `timeout_add_local*` 永远挂在进程的默认主上下文上(与当前线程的默认上下文无关),
    /// 所以循环必须跑在默认上下文上。默认上下文同一时刻只能被一个线程持有:这几个用例
    /// 借一把锁排队,免得并行跑时互相抢。
    fn deliveries(wait: Duration, read: impl FnOnce(Box<dyn FnOnce(Option<&'static str>) + 'static>)) -> Vec<ClipboardRead<&'static str>> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let context = gtk::glib::MainContext::default();
        let _owner = context.acquire().expect("别的线程正持有默认主上下文");
        let received = Rc::new(RefCell::new(Vec::new()));
        let loop_ = gtk::glib::MainLoop::new(Some(&context), false);
        let record = received.clone();
        read_clipboard_within(wait, read, move |result| record.borrow_mut().push(result));
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(wait + Duration::from_millis(200), move || quit.quit());
        loop_.run();
        let deliveries = received.borrow().clone();
        deliveries
    }

    #[test]
    fn clipboard_read_hands_over_what_came_back() {
        let got = deliveries(Duration::from_millis(50), |done| {
            gtk::glib::timeout_add_local_once(Duration::from_millis(10), move || done(Some("text")));
        });
        assert_eq!(got, [ClipboardRead::Read(Some("text"))]);
    }

    #[test]
    fn a_silent_clipboard_times_out() {
        // 读取发起之后没有任何回音。
        let got = deliveries(Duration::from_millis(20), |_| {});
        assert_eq!(got, [ClipboardRead::TimedOut]);
    }

    #[test]
    fn a_late_read_is_not_delivered_twice() {
        // 上限(20ms)先到,读取(80ms)才回来:只报一次等不到。
        let got = deliveries(Duration::from_millis(20), |done| {
            gtk::glib::timeout_add_local_once(Duration::from_millis(80), move || done(Some("late")));
        });
        assert_eq!(got, [ClipboardRead::TimedOut]);
    }

    fn export(text: &str, markdown: &str, html: &str) -> SelectionExport {
        SelectionExport {
            text: text.into(),
            markdown: markdown.into(),
            html: html.into(),
        }
    }

    #[test]
    fn copy_takes_the_text_of_its_mode() {
        let selection = export("加粗文字", "**加粗文字**", "<b>加粗文字</b>");
        let content = |mode| copy_content(mode, &selection).expect("有选区就有内容");
        assert_eq!(content(CopyMode::Markdown).text, "**加粗文字**");
        assert_eq!(content(CopyMode::PlainText).text, "加粗文字");
        assert_eq!(content(CopyMode::Html).text, "<b>加粗文字</b>");
        // 只有「拷贝」带 HTML;其余三种都只写纯文本。
        let formatted = content(CopyMode::Formatted);
        assert_eq!(formatted.text, "加粗文字");
        assert_eq!(formatted.html.as_deref(), Some("<b>加粗文字</b>"));
        for mode in [CopyMode::Markdown, CopyMode::PlainText, CopyMode::Html] {
            assert!(content(mode).html.is_none(), "{mode:?} 不该带 HTML");
        }
    }

    #[test]
    fn copy_without_a_selection_has_nothing_to_copy() {
        // 选区为空:四种模式都没有可复制的内容(状态栏报「当前没有可复制的文本」)。
        for mode in [CopyMode::Formatted, CopyMode::Markdown, CopyMode::PlainText, CopyMode::Html] {
            assert!(copy_content(mode, &SelectionExport::default()).is_none(), "{mode:?}");
        }
        // 「拷贝」只要 HTML 非空就有内容:整张表格的纯文本可能是空的。
        let table = export("", "", "<table><tr><td>一</td></tr></table>");
        assert_eq!(copy_content(CopyMode::Markdown, &table), None);
        let formatted = copy_content(CopyMode::Formatted, &table).expect("有 HTML 就有内容");
        assert!(formatted.text.is_empty());
        assert_eq!(formatted.html.as_deref(), Some("<table><tr><td>一</td></tr></table>"));
    }

    #[test]
    fn selection_export_defaults_missing_fields_to_empty() {
        assert_eq!(SelectionExport::from_payload(None), SelectionExport::default());
        assert_eq!(SelectionExport::from_payload(Some(&json!({ "text": "一" }))), export("一", "", ""));
        // 字段类型不对时也当作空串,不 panic。
        assert_eq!(SelectionExport::from_payload(Some(&json!({ "markdown": 3 }))), SelectionExport::default());
    }

    #[test]
    fn visual_paste_parses_text_as_markdown() {
        let command = paste_command(false, Some("# 标题"), None).expect("有文本就能粘贴");
        assert_eq!(command.command, "pasteMarkdown");
        assert_eq!(command.text.as_deref(), Some("# 标题"));
        assert!(command.html.is_none());
        assert!(!command.requests_formatted());
        assert_eq!(command.payload(), json!({ "command": "pasteMarkdown", "text": "# 标题" }));
    }

    #[test]
    fn visual_paste_hands_text_and_html_to_the_kernel() {
        // 带 HTML:两个都给内核,由内核决定用哪个。
        let command = paste_command(false, Some("加粗文字"), Some("<b>加粗文字</b>")).expect("有文本就能粘贴");
        assert_eq!(command.command, "pasteClipboard");
        assert_eq!(command.text.as_deref(), Some("加粗文字"));
        assert_eq!(command.html.as_deref(), Some("<b>加粗文字</b>"));
        assert!(command.requests_formatted());
        // 只有 HTML(从只提供富文本的应用复制):同样走富文本粘贴,载荷里没有 text。
        let html_only = paste_command(false, None, Some("<b>加粗文字</b>")).expect("有 HTML 就能粘贴");
        assert_eq!(html_only.command, "pasteClipboard");
        assert!(html_only.text.is_none());
        assert_eq!(
            html_only.payload(),
            json!({ "command": "pasteClipboard", "html": "<b>加粗文字</b>" })
        );
    }

    #[test]
    fn source_paste_inserts_text_literally() {
        // 源码模式:不看 HTML,按字面插入纯文本;没有文本就没有可粘贴的内容。
        let command = paste_command(true, Some("# 标题"), Some("<b>加粗文字</b>")).expect("有文本就能粘贴");
        assert_eq!(command.command, "pasteText");
        assert_eq!(command.text.as_deref(), Some("# 标题"));
        assert!(command.html.is_none());
        assert_eq!(paste_command(true, None, Some("<b>加粗文字</b>")), None);
    }

    #[test]
    fn empty_clipboard_has_nothing_to_paste() {
        // 空串与空白:macOS 只把空串当作没有;空白是真实内容。
        assert_eq!(paste_command(false, None, None), None);
        assert_eq!(paste_command(false, Some(""), Some("")), None);
        assert_eq!(paste_command(true, Some(""), None), None);
        assert!(paste_command(false, Some("  "), None).is_some());
        // 「粘贴为纯文本」:只读纯文本,可视模式仍按 Markdown 解析。
        assert_eq!(paste_command(false, Some("**粗**"), None).unwrap().command, "pasteMarkdown");
    }

    #[test]
    fn reply_statuses_match_the_macos_wording_rules() {
        // 失败:无论回包怎么说都算拒收。
        assert_eq!(paste_status(&CommandReply::default(), false, false), PasteStatus::Failed);
        assert_eq!(paste_status(&CommandReply::default(), true, true), PasteStatus::Failed);

        let ok = |outcome: Option<&str>, error: Option<&str>| CommandReply { success: true, outcome: outcome.map(str::to_string), error: error.map(str::to_string) };
        // 可视模式。
        fn visual(reply: &CommandReply) -> PasteStatus {
            paste_status(reply, false, false)
        }
        assert_eq!(visual(&ok(Some("markdown"), None)), PasteStatus::Markdown);
        assert_eq!(visual(&ok(Some("normalized"), None)), PasteStatus::Normalized);
        assert_eq!(visual(&ok(Some("formatted"), None)), PasteStatus::Formatted);
        assert_eq!(visual(&ok(Some("plainText"), None)), PasteStatus::PlainTextFallback);
        let with_reason = ok(Some("plainText"), Some("表格结构无法还原"));
        assert_eq!(visual(&with_reason), PasteStatus::PlainTextWithReason("表格结构无法还原".into()));
        // 回包没有说明结果:不带 HTML 的按纯文本报。
        assert_eq!(visual(&ok(None, None)), PasteStatus::PlainText);
        // 带了 HTML 的命令:按格式化内容报。
        let unexplained = ok(None, None);
        assert_eq!(paste_status(&unexplained, false, true), PasteStatus::Formatted);

        // 源码模式:按字面插入是常态,「退回纯文本」的两句都不报。
        let source_fallback = ok(Some("plainText"), Some("原因"));
        assert_eq!(paste_status(&source_fallback, true, false), PasteStatus::PlainText);
        assert_eq!(paste_status(&ok(Some("plainText"), None), true, false), PasteStatus::PlainText);
    }

    #[test]
    fn command_reply_parses_the_payload() {
        assert_eq!(CommandReply::from_payload(None), CommandReply::default());
        assert_eq!(
            CommandReply::from_payload(Some(&json!({ "success": true, "outcome": "markdown" }))),
            CommandReply { success: true, outcome: Some("markdown".into()), error: None }
        );
        // outcome 可能缺省(无结果的命令),error 可能是空串:都当作没有。
        assert_eq!(
            CommandReply::from_payload(Some(&json!({ "success": true, "outcome": null, "error": "" }))),
            CommandReply { success: true, outcome: None, error: None }
        );
    }

    #[test]
    fn clipboard_kinds_report_content() {
        assert!(!ClipboardKinds::default().has_content());
        for kinds in [
            ClipboardKinds { files: true, ..Default::default() },
            ClipboardKinds { bitmap: true, ..Default::default() },
            ClipboardKinds { text: true, ..Default::default() },
            ClipboardKinds { html: true, ..Default::default() },
        ] {
            assert!(kinds.has_content(), "{kinds:?}");
        }
    }
}
