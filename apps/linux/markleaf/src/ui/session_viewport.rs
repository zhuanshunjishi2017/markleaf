// 会话恢复里的阅读位置与选区:每个标签记着滚到了哪里、选了什么,退出时进会话清单,
// 下次启动时随 loadDocument 交还给内核。
// 只管「记什么、值合不合规、拼成什么载荷」,不碰 WebView;收发在 ui::window。
//
// 恢复只有这一条路:随 loadDocument 一起下发(main.ts 的 loadDocument 分支认
// scrollTop、readingAnchor、visualSelection、sourceSelection 四个键,按载入后的编辑模式
// 挑选区,并把位置夹到文档范围之内)。载入之后再发 restoreViewport 也行,但两条路做
// 同一件事容易走出两种结果,所以只用一条。
//
// 清单可能被改坏:每个字段先过一遍校验,不合规的那一项不写进载荷——坏的只是这一项,
// 其余照常恢复。
use serde_json::{json, Value};

use crate::data::session::{ReadingAnchor, SelectionRange, SessionTab};

/// 滚动位置:正的、有限的数才恢复。0 就是文档顶部——内核载入之后本来就停在那里,
/// 不必特意恢复;负数、NaN 对内核没有意义。
fn scroll_top_of(value: f64) -> Option<f64> {
    (value.is_finite() && value > 0.0 && value <= 1_000_000_000.0).then_some(value)
}

/// 一个编辑模式下的选区:两个非负整数。
fn selection_of(from: i64, to: i64) -> Option<SelectionRange> {
    (from >= 0 && to >= 0).then_some(SelectionRange { from, to })
}

/// 阅读锚点能不能交给内核(对齐 editor-core 的 isReadingAnchorInput:kind 是两种之一,
/// ordinal / total / fraction 是数,token 是字符串)。
fn anchor_of(anchor: &ReadingAnchor) -> Option<&ReadingAnchor> {
    (matches!(anchor.kind.as_str(), "visual" | "source") && anchor.fraction.is_finite()).then_some(anchor)
}

/// 一个标签的阅读位置与选区(宿主侧的记账;与清单里 SessionTab 的同名字段一一对应)。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Viewport {
    pub scroll_top: f64,
    pub reading_anchor: Option<ReadingAnchor>,
    /// 可视化模式下的选区(ProseMirror 的位置)。
    pub visual_selection: Option<SelectionRange>,
    /// 源码模式下的选区(CodeMirror 的位置)。
    pub source_selection: Option<SelectionRange>,
}

impl Viewport {
    /// 从清单里的记录恢复出初值。
    pub fn from_tab(tab: &SessionTab) -> Self {
        Self {
            scroll_top: tab.scroll_top,
            reading_anchor: tab.reading_anchor.clone(),
            visual_selection: tab.visual_selection,
            source_selection: tab.source_selection,
        }
    }

    /// 写进清单里的记录。
    pub fn write_to(&self, tab: &mut SessionTab) {
        tab.scroll_top = self.scroll_top;
        tab.reading_anchor = self.reading_anchor.clone();
        tab.visual_selection = self.visual_selection;
        tab.source_selection = self.source_selection;
    }

    /// selectionChanged:只更新对应模式的选区(可视化与源码的位置是两套坐标,各记各的)。
    /// 内核报的位置是文档里的偏移,不会是负数;真是负数就当没有选区。
    pub fn note_selection(&mut self, source_mode: bool, from: i64, to: i64) {
        let selection = selection_of(from, to);
        if source_mode {
            self.source_selection = selection;
        } else {
            self.visual_selection = selection;
        }
    }

    /// requestSnapshot 的回包:更新滚动位置与阅读锚点,选区不动。
    /// 回包里没有滚动位置、或它不合规:什么都不改(内核给的值一直是对的,这一步只是防御)。
    pub fn note_position(&mut self, payload: Option<&Value>) {
        let top = payload.and_then(|payload| payload.get("scrollTop")).and_then(Value::as_f64);
        if top == Some(0.0) {
            self.note_loaded();
            return;
        }
        let Some(top) = top.and_then(scroll_top_of) else {
            return;
        };
        self.scroll_top = top;
        self.reading_anchor = payload
            .and_then(|payload| payload.get("readingAnchor"))
            .and_then(|value| serde_json::from_value::<ReadingAnchor>(value.clone()).ok())
            .and_then(|anchor| anchor_of(&anchor).cloned());
    }

    /// 新文档载入了:回到顶部,没有锚点。选区留着——loadDocument 的回执先于内核报的
    /// 新选区到达,清掉的话会把刚恢复的选区抹掉。
    pub fn note_loaded(&mut self) {
        self.scroll_top = 0.0;
        self.reading_anchor = None;
    }

    /// loadDocument 载荷里与阅读位置、选区有关的字段。没有可恢复的就是空对象——
    /// 调用方把它并进载荷即可,不必再判断。
    ///
    /// 两份选区都给:内核按载入后的编辑模式自己挑(visualSelection 给可视化模式,
    /// sourceSelection 给源码模式与纯文本文档),所以调用方不需要知道文档当时是什么模式。
    pub fn load_fields(&self) -> Value {
        let mut fields = json!({});
        if let Some(top) = scroll_top_of(self.scroll_top) {
            fields["scrollTop"] = json!(top);
        }
        if let Some(anchor) = self.reading_anchor.as_ref().and_then(anchor_of) {
            fields["readingAnchor"] = json!(anchor);
        }
        for (key, selection) in [("visualSelection", self.visual_selection), ("sourceSelection", self.source_selection)] {
            if let Some(range) = selection.filter(|range| range.from >= 0 && range.to >= 0) {
                fields[key] = json!({ "from": range.from, "to": range.to });
            }
        }
        fields
    }
}

/// 建一个标签时就要带上的会话状态(会话恢复出来的标签才有;平时打开的文档是 `None`)。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RestoreTab {
    pub recovery_id: Option<String>,
    pub save_format: Option<crate::data::recovery::SaveFormat>,
    /// 未命名文档的序号:沿用记录里的,标签还叫「未命名 N」。
    pub untitled_sequence: Option<u32>,
    pub detached_plain_text: bool,
    /// 上次是在源码模式:随 loadDocument 交下去,内核载入后直接进源码模式。
    pub source_mode: bool,
    /// 上次读到哪里、选了什么。
    pub viewport: Viewport,
}

/// 从清单里的记录取出建标签要带上的状态。
pub fn restore_tab_of(tab: &SessionTab) -> RestoreTab {
    RestoreTab {
        recovery_id: tab.document_id.clone(),
        save_format: tab.save_format.clone(),
        untitled_sequence: tab.untitled_sequence,
        detached_plain_text: tab.detached_file_extension.as_deref().is_some_and(|ext| ext.eq_ignore_ascii_case("txt")),
        source_mode: tab.source_mode,
        viewport: Viewport::from_tab(tab),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(kind: &str, ordinal: i64, fraction: f64) -> ReadingAnchor {
        ReadingAnchor { kind: kind.into(), ordinal, total: 40, token: "第二节".into(), fraction }
    }

    fn recorded() -> Viewport {
        Viewport {
            scroll_top: 420.5,
            reading_anchor: Some(anchor("visual", 7, 0.5)),
            visual_selection: Some(SelectionRange { from: 3, to: 9 }),
            source_selection: Some(SelectionRange { from: 30, to: 90 }),
        }
    }

    #[test]
    fn detached_text_documents_keep_their_type_independently_of_source_mode() {
        let tab = SessionTab { detached_file_extension: Some("txt".into()), ..Default::default() };
        let saved = serde_json::to_string(&tab).unwrap();
        assert!(restore_tab_of(&serde_json::from_str(&saved).unwrap()).detached_plain_text);
        let markdown = SessionTab { source_mode: true, ..Default::default() };
        assert!(!restore_tab_of(&markdown).detached_plain_text);
    }

    #[test]
    fn selections_are_kept_per_mode() {
        let mut viewport = Viewport::default();
        viewport.note_selection(false, 3, 9);
        viewport.note_selection(true, 30, 90);
        // 源码模式的选区不动可视化模式的那份,反之亦然。
        assert_eq!(viewport.visual_selection, Some(SelectionRange { from: 3, to: 9 }));
        assert_eq!(viewport.source_selection, Some(SelectionRange { from: 30, to: 90 }));
        // 光标收起(from == to)也是一次合法的选区:记下光标在哪。
        viewport.note_selection(false, 12, 12);
        assert_eq!(viewport.visual_selection, Some(SelectionRange { from: 12, to: 12 }));
        // 负数不可能是文档里的位置:当没有选区。
        viewport.note_selection(true, -1, 4);
        assert_eq!(viewport.source_selection, None);
    }

    #[test]
    fn the_snapshot_reply_moves_the_position_but_not_the_selections() {
        let mut viewport = recorded();
        viewport.note_selection(true, 100, 110);
        let reply = json!({ "markdown": "a", "scrollTop": 900, "readingAnchor": { "kind": "source", "ordinal": 3, "total": 10, "token": "c", "fraction": 0.0 } });
        viewport.note_position(Some(&reply));
        assert_eq!(viewport.scroll_top, 900.0);
        assert_eq!(viewport.reading_anchor.as_ref().map(|a| a.kind.as_str()), Some("source"));
        assert_eq!(viewport.source_selection, Some(SelectionRange { from: 100, to: 110 }));
    }

    #[test]
    fn scrolling_back_to_the_top_clears_the_previous_reading_anchor() {
        let mut viewport = recorded();
        viewport.note_position(Some(&json!({ "scrollTop": 0 })));
        assert_eq!(viewport.scroll_top, 0.0);
        assert!(viewport.reading_anchor.is_none());
    }

    #[test]
    fn a_missing_or_bad_position_changes_nothing() {
        for reply in [None, Some(json!({})), Some(json!({ "scrollTop": "7" })), Some(json!({ "scrollTop": -1 }))] {
            let mut viewport = recorded();
            viewport.note_position(reply.as_ref());
            assert_eq!(viewport, recorded(), "{reply:?}");
        }
        // 锚点坏了只丢锚点:没有锚点时按滚动位置恢复,一样能用。
        let mut viewport = recorded();
        viewport.note_position(Some(&json!({ "scrollTop": 5, "readingAnchor": "nope" })));
        assert_eq!(viewport.scroll_top, 5.0);
        assert!(viewport.reading_anchor.is_none());
    }

    #[test]
    fn loading_a_document_returns_to_the_top_and_keeps_the_selections() {
        let mut viewport = recorded();
        viewport.note_loaded();
        assert_eq!(viewport.scroll_top, 0.0);
        assert!(viewport.reading_anchor.is_none());
        assert_eq!(viewport.visual_selection, Some(SelectionRange { from: 3, to: 9 }));
        assert_eq!(viewport.source_selection, Some(SelectionRange { from: 30, to: 90 }));
    }

    #[test]
    fn the_load_fields_carry_the_position_and_both_selections() {
        assert_eq!(
            recorded().load_fields(),
            json!({
                "scrollTop": 420.5,
                "readingAnchor": { "kind": "visual", "ordinal": 7, "total": 40, "token": "第二节", "fraction": 0.5 },
                "visualSelection": { "from": 3, "to": 9 },
                "sourceSelection": { "from": 30, "to": 90 },
            })
        );
        // 刚打开、没滚动也没选过的文档:没有可恢复的,载荷里不添任何字段。
        assert_eq!(Viewport::default().load_fields(), json!({}));
    }

    #[test]
    fn damaged_manifest_values_are_left_out_instead_of_being_sent() {
        let mut damaged = Viewport::from_tab(&SessionTab {
            scroll_top: -4.0,
            reading_anchor: Some(anchor("weird", 0, f64::NAN)),
            visual_selection: Some(SelectionRange { from: 5, to: -1 }),
            source_selection: Some(SelectionRange { from: -2, to: 8 }),
            ..SessionTab::from_path("/tmp/a.md")
        });
        assert_eq!(damaged.load_fields(), json!({}));
        // 一项坏了只丢那一项,其余照常恢复。
        damaged = recorded();
        damaged.reading_anchor = Some(anchor("visual", 0, f64::NAN));
        damaged.visual_selection = Some(SelectionRange { from: -1, to: 4 });
        let fields = damaged.load_fields();
        assert!(fields.get("readingAnchor").is_none());
        assert!(fields.get("visualSelection").is_none());
        assert_eq!(fields["scrollTop"], json!(420.5));
        assert_eq!(fields["sourceSelection"], json!({ "from": 30, "to": 90 }));
    }

    #[test]
    fn the_tab_state_comes_from_the_manifest_record() {
        let tab = SessionTab {
            untitled_sequence: Some(3),
            source_mode: true,
            scroll_top: 420.5,
            visual_selection: Some(SelectionRange { from: 3, to: 9 }),
            ..SessionTab::from_path("/tmp/a.md")
        };
        let restore = restore_tab_of(&tab);
        assert_eq!(restore.untitled_sequence, Some(3));
        assert!(restore.source_mode);
        assert_eq!(restore.viewport.scroll_top, 420.5);
        assert_eq!(restore.viewport.visual_selection, Some(SelectionRange { from: 3, to: 9 }));
        // 有路径的文档没有未命名序号;平时打开的文档什么都不带。
        assert_eq!(restore_tab_of(&SessionTab::from_path("/tmp/a.md")), RestoreTab::default());
    }

    #[test]
    fn the_viewport_round_trips_through_the_manifest_record() {
        let mut tab = SessionTab::from_path("/tmp/a.md");
        recorded().write_to(&mut tab);
        assert_eq!(Viewport::from_tab(&tab), recorded());
        // 清单里的键名与形状由 data::session 的往返测试保证。
        let text = serde_json::to_string(&tab).expect("serialize");
        assert!(text.contains("\"visualSelection\":{\"from\":3,\"to\":9}"), "{text}");
        assert!(text.contains("\"scrollTop\":420.5"), "{text}");
    }
}
