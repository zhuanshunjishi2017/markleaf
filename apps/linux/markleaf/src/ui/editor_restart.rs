// 重启编辑器:重新载入编辑器页面,把当前内容原样放回去(对齐 macOS 的 restartEditor)。
// 页面卡住、渲染出错时用它换一个干净的编辑器,未保存的修改不丢。
// 只算「回放时给内核的载荷」,不碰 WebView;取快照、重载在 ui::window。
use serde_json::{json, Value};

/// 快照里取到的、重启后要放回去的内容与状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartSnapshot {
    /// 编辑器此刻的内容(含未保存的修改)。
    pub markdown: String,
    /// 内核记着的「已保存」基线;文档从没保存过(未命名的新文档)时没有。
    pub saved_markdown: Option<String>,
    /// 重启前文档是不是脏的(有未保存的修改)。
    pub dirty: bool,
    /// 文档类型(markdown / plainText)。
    pub document_type: String,
    /// 重启前是不是只读。
    pub read_only: bool,
    /// 重启前是不是源码模式。
    pub source_mode: bool,
}

impl RestartSnapshot {
    /// 从内核对 requestSnapshot 的回包里取。回包没有 markdown 就当取不到
    /// (调用方据此报「编辑器重启失败」,不动编辑器)。
    ///
    /// 脏不脏以宿主记的为准(内核的 dirtyChanged 一直在同步它):回包里的 savedMarkdown
    /// 只用来给干净的文档恢复基线。
    pub fn from_reply(payload: Option<&Value>, dirty: bool, document_type: &str, read_only: bool) -> Option<Self> {
        let payload = payload?;
        let markdown = payload.get("markdown")?.as_str()?.to_string();
        Some(Self {
            markdown,
            saved_markdown: payload.get("savedMarkdown").and_then(Value::as_str).map(str::to_string),
            dirty,
            document_type: document_type.to_string(),
            read_only,
            source_mode: payload.get("sourceMode").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// 回放的载入载荷(发给内核的 loadDocument)。
///
/// 与打开文档时的载荷是同一套字段,区别只在脏标记怎么来:
///
/// - 重启前是脏的:`initialDirty` 为真,内核把基线置空——重启之后文档照旧是脏的,
///   保存、关闭时问「是否保存」都和没重启一样。
/// - 重启前是干净的:`initialDirty` 为假,并把快照带回的基线一起交回去。不带的话内核
///   拿载入的内容当基线,结果也是干净的;带上是为了和重启前完全一致(比如基线与当前
///   内容只在换行符上不同的情形)。
///
/// 阅读位置不恢复,回到文档顶部(与 macOS 相同):重启是出了问题时换一个干净编辑器的
/// 补救操作,不是会话恢复。
pub fn replay_payload(snapshot: &RestartSnapshot) -> Value {
    let mut payload = json!({
        "markdown": snapshot.markdown,
        "documentType": snapshot.document_type,
        "readOnly": snapshot.read_only,
        "initialDirty": snapshot.dirty,
        "sourceMode": snapshot.source_mode,
        "scrollTop": 0,
        "restoreViewState": true,
    });
    if let Some(saved) = &snapshot.saved_markdown {
        payload["savedMarkdown"] = json!(saved);
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(markdown: &str, saved: Option<&str>, source_mode: bool) -> Value {
        json!({
            "markdown": markdown,
            "savedMarkdown": saved,
            "sourceMode": source_mode,
            "scrollTop": 420,
            "readingAnchor": { "before": "x" },
        })
    }

    fn snapshot(dirty: bool, source_mode: bool) -> RestartSnapshot {
        RestartSnapshot {
            markdown: "# 标题\n\n正文".into(),
            saved_markdown: Some("# 标题\n\n旧正文".into()),
            dirty,
            document_type: "markdown".into(),
            read_only: false,
            source_mode,
        }
    }

    #[test]
    fn the_reply_is_read_from_the_kernel_snapshot() {
        let found = RestartSnapshot::from_reply(Some(&reply("# a\n\nb", Some("# a\n\nold"), true)), true, "markdown", false)
            .expect("回包里有 markdown 就取得到");
        assert_eq!(found.markdown, "# a\n\nb");
        assert_eq!(found.saved_markdown.as_deref(), Some("# a\n\nold"));
        assert!(found.dirty);
        assert!(found.source_mode);
        assert_eq!(found.document_type, "markdown");
        // 没保存过的文档:没有基线。
        let fresh = RestartSnapshot::from_reply(Some(&reply("", Some(""), false)), false, "plainText", false).expect("取得到");
        assert_eq!(fresh.saved_markdown.as_deref(), Some(""));
        assert_eq!(fresh.document_type, "plainText");
        assert!(!fresh.dirty);
    }

    #[test]
    fn a_reply_without_markdown_cannot_be_replayed() {
        // 取不到内容就不能重启:编辑器要是重载了、内容却没放回去,未保存的修改就丢了。
        assert!(RestartSnapshot::from_reply(None, true, "markdown", false).is_none());
        assert!(RestartSnapshot::from_reply(Some(&json!({ "savedMarkdown": "x" })), true, "markdown", false).is_none());
        assert!(RestartSnapshot::from_reply(Some(&json!({ "markdown": 42 })), true, "markdown", false).is_none());
        // 回包里没说源码模式:按可视化模式。
        let found = RestartSnapshot::from_reply(Some(&json!({ "markdown": "a" })), true, "markdown", false).expect("取得到");
        assert!(!found.source_mode);
        assert!(found.saved_markdown.is_none());
    }

    #[test]
    fn a_dirty_document_stays_dirty_after_the_restart() {
        // 有未保存的修改:回放后照旧是脏的——关闭时还要问「是否保存」。
        let payload = replay_payload(&snapshot(true, false));
        assert_eq!(payload["initialDirty"], json!(true));
        assert_eq!(payload["markdown"], json!("# 标题\n\n正文"));
        assert_eq!(payload["documentType"], json!("markdown"));
        assert_eq!(payload["readOnly"], json!(false));
        assert_eq!(payload["sourceMode"], json!(false));
        assert_eq!(payload["scrollTop"], json!(0));
        assert_eq!(payload["restoreViewState"], json!(true));
    }

    #[test]
    fn a_clean_document_stays_clean_with_its_saved_baseline() {
        // 没有未保存的修改:回放后还是干净的,基线照旧。
        let payload = replay_payload(&snapshot(false, false));
        assert_eq!(payload["initialDirty"], json!(false));
        assert_eq!(payload["savedMarkdown"], json!("# 标题\n\n旧正文"));
    }

    #[test]
    fn the_untitled_document_gets_no_baseline() {
        // 未命名的新文档从没保存过(没有基线),但一直是脏的:回放后还是脏的,也没有基线可交。
        let mut untitled = snapshot(true, false);
        untitled.saved_markdown = None;
        let payload = replay_payload(&untitled);
        assert_eq!(payload["initialDirty"], json!(true));
        assert!(payload.get("savedMarkdown").is_none());
    }

    #[test]
    fn read_only_and_source_mode_survive_the_restart() {
        // 只读文档重启后还是只读;源码模式下重启,回来的还是源码模式。
        let mut state = snapshot(true, true);
        state.read_only = true;
        let payload = replay_payload(&state);
        assert_eq!(payload["readOnly"], json!(true));
        assert_eq!(payload["sourceMode"], json!(true));
        state.source_mode = false;
        assert_eq!(replay_payload(&state)["sourceMode"], json!(false));
    }

    #[test]
    fn the_reading_position_is_not_restored() {
        // 回到文档顶部(与 macOS 相同):快照里的阅读位置不进载荷。
        let found = RestartSnapshot::from_reply(Some(&reply("a", Some("a"), false)), false, "markdown", false).expect("取得到");
        let payload = replay_payload(&found);
        assert_eq!(payload["scrollTop"], json!(0));
        assert!(payload.get("readingAnchor").is_none());
    }
}
