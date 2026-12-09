// 会话纪律:documentId + revision 门控与 requestId 配对。
// 语义对齐 Windows EditorSession.Accept / Android EditorSessionState,
// 含已知 bug 修正:文档切换必须重置 confirmed revision
// (Windows 端不重置导致新文档消息被吞,见 spec §4.2)。
use super::protocol::{EditorEnvelope, EditorMessageType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptDecision {
    Accept,
    RejectStale,
    RejectWrongDocument,
}

#[derive(Debug, Default)]
pub struct EditorSessionState {
    document_id: String,
    confirmed_revision: i64,
    pending_requests: std::collections::HashMap<String, EditorMessageType>,
}

impl EditorSessionState {
    pub fn new() -> Self {
        Self::default()
    }

    /// 开始新文档:重置 documentId 与 confirmed revision(修正项)。
    pub fn start_document(&mut self, document_id: &str) {
        self.document_id = document_id.to_string();
        self.confirmed_revision = 0;
        self.pending_requests.clear();
    }

    /// 直接确认 revision(如宿主本地推进)。
    pub fn confirm_revision(&mut self, revision: i64) {
        if revision > self.confirmed_revision {
            self.confirmed_revision = revision;
        }
    }

    /// 由编辑器消息确认 revision(documentLoaded/stylesApplied/snapshot 类)。
    pub fn confirm(&mut self, message: &EditorEnvelope) {
        if message.document_id == self.document_id {
            if message.message_type == EditorMessageType::DocumentLoaded {
                // 回执重置基线(max 语义无法把基线拉回 0,见 accept 的豁免说明)。
                self.confirmed_revision = message.revision.max(0);
            } else {
                self.confirm_revision(message.revision);
            }
        }
    }

    /// 门控:仅接受当前文档且 revision 未回退的消息。拒绝时由调用方记日志。
    /// documentLoaded 豁免:它是前端对 loadDocument 的回执,宣告文档已按宿主
    /// 下发内容重置(前端 revision 归 0)。竞态下旧文档的迟到消息(rev=N)可能
    /// 先于回执到达并推高基线,按旧基线拒绝回执会让新文档的全部后续消息
    /// 永远被拒(编辑器冻结)。对齐 Android ac280dab / Windows 宿主的处理:
    /// 回执无条件接受并由调用方把基线重置为回执 revision。
    pub fn accept(&self, message: &EditorEnvelope) -> AcceptDecision {
        if message.document_id != self.document_id {
            return AcceptDecision::RejectWrongDocument;
        }
        if message.message_type == EditorMessageType::DocumentLoaded {
            return AcceptDecision::Accept;
        }
        if message.revision < self.confirmed_revision {
            return AcceptDecision::RejectStale;
        }
        AcceptDecision::Accept
    }

    /// 注册一个待完成请求,返回 requestId。
    pub fn register_request(&mut self, response_type: EditorMessageType) -> String {
        let id = format!("req-{}", uuid_v4());
        self.pending_requests.insert(id.clone(), response_type);
        id
    }

    /// 完成请求:存在且响应类型匹配时返回 true(并移除)。
    pub fn complete_request(&mut self, request_id: &str, response_type: EditorMessageType) -> bool {
        match self.pending_requests.remove(request_id) {
            Some(expected) => expected == response_type,
            None => false,
        }
    }

    pub fn document_id(&self) -> &str {
        &self.document_id
    }

    /// 此刻已确认的修订号。发一条「回包会原样带回修订号」的请求时带上它
    /// (如图表另存为):回包若在文档被改过之后才到,修订号就落在基线之前,门控会拒掉它。
    pub fn confirmed_revision(&self) -> i64 {
        self.confirmed_revision
    }
}
// 轻量唯一 id(glib/gtk 无关;协议 requestId 无格式要求,唯一即可)。
fn uuid_v4() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // 进程内单调计数保证同纳秒冲突也不重复。
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:016x}{counter:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(document_id: &str, revision: i64, message_type: EditorMessageType) -> EditorEnvelope {
        EditorEnvelope {
            protocol_version: 1,
            message_type,
            document_id: document_id.to_string(),
            revision,
            request_id: None,
            payload: None,
        }
    }

    #[test]
    fn messages_of_another_document_are_rejected() {
        let mut session = EditorSessionState::new();
        session.start_document("doc-a");
        assert_eq!(session.accept(&envelope("doc-b", 1, EditorMessageType::DirtyChanged)), AcceptDecision::RejectWrongDocument);
        assert_eq!(session.accept(&envelope("doc-a", 1, EditorMessageType::DirtyChanged)), AcceptDecision::Accept);
        assert_eq!(session.document_id(), "doc-a");
    }

    #[test]
    fn messages_older_than_the_confirmed_revision_are_rejected() {
        let mut session = EditorSessionState::new();
        session.start_document("doc-a");
        session.confirm(&envelope("doc-a", 5, EditorMessageType::DirtyChanged));
        assert_eq!(session.confirmed_revision(), 5);
        assert_eq!(session.accept(&envelope("doc-a", 4, EditorMessageType::DirtyChanged)), AcceptDecision::RejectStale);
        // 等于基线的放行(同一修订号的消息可以有多条)。
        assert_eq!(session.accept(&envelope("doc-a", 5, EditorMessageType::DirtyChanged)), AcceptDecision::Accept);
        // 修订号只升不降:迟到的旧消息不把基线拉回去。
        session.confirm(&envelope("doc-a", 2, EditorMessageType::DirtyChanged));
        assert_eq!(session.confirmed_revision(), 5);
    }

    #[test]
    fn a_reply_that_echoes_the_revision_of_its_request_survives_only_while_the_document_is_unchanged() {
        // 图表另存为:发请求时记下已确认的修订号,内核把它原样带回。
        let mut session = EditorSessionState::new();
        session.start_document("doc-a");
        session.confirm(&envelope("doc-a", 3, EditorMessageType::DirtyChanged));
        let requested_at = session.confirmed_revision();
        let reply = envelope("doc-a", requested_at, EditorMessageType::MermaidImageExport);
        assert_eq!(session.accept(&reply), AcceptDecision::Accept, "文档没动过:回包放行");
        // 文档改过之后(修订号前进)同一个回包才到:它是改之前的那张图表,拒掉。
        session.confirm(&envelope("doc-a", 4, EditorMessageType::DirtyChanged));
        assert_eq!(session.accept(&reply), AcceptDecision::RejectStale);
        // 带着当前修订号的请求则照常放行。
        let fresh = envelope("doc-a", session.confirmed_revision(), EditorMessageType::MermaidImageExport);
        assert_eq!(session.accept(&fresh), AcceptDecision::Accept);
    }

    #[test]
    fn loading_a_document_resets_the_baseline() {
        let mut session = EditorSessionState::new();
        session.start_document("doc-a");
        session.confirm(&envelope("doc-a", 7, EditorMessageType::DirtyChanged));
        // 重新载入同一份文档:回执无条件接受,基线回到回执的修订号。
        assert_eq!(session.accept(&envelope("doc-a", 0, EditorMessageType::DocumentLoaded)), AcceptDecision::Accept);
        session.confirm(&envelope("doc-a", 0, EditorMessageType::DocumentLoaded));
        assert_eq!(session.confirmed_revision(), 0);
        // 换文档:旧的回包(documentId 不同)一律拒。
        session.start_document("doc-b");
        assert_eq!(session.accept(&envelope("doc-a", 0, EditorMessageType::MermaidImageExport)), AcceptDecision::RejectWrongDocument);
    }
}
