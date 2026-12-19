import Foundation

func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    guard condition() else {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

let markdown = [
    "# 标题",
    "",
    "Plain <script>alert(1)</script> and **bold** and `code`.",
    "",
    "- [x] done",
    "- [ ] todo",
    "",
    "> quote",
    "",
    "```swift",
    "let x = 1",
    "```",
    "",
    "| Name | Count |",
    "| --- | ---: |",
    "| Apples | 3 |",
    "",
    "| Name | Count |",
    "| --- | ---: |",
    "",
    "| Alpha | 1 |",
    "",
    "| Beta | 2 |",
    "",
    "Paragraph after the separated table.",
    "",
    "![Figure](figure.png)",
    "![Bad](../../secret.png)",
    "",
"Inline $x^2$ formula.",
"Alpha $\\alpha_1 \\times \\beta^{2n}$ formula.",
].joined(separator: "\n")

let html = QuickLookHTMLRenderer.document(
    title: "Sample",
    markdown: markdown,
    isPlainText: false
)

let separatedRows = QuickLookHTMLRenderer.document(
    title: "Separated rows",
    markdown: [
        "| Name | Count |",
        "| --- | ---: |",
        "",
        "| Alpha | 1 |",
        "",
        "| Beta | 2 |",
        "",
        "After",
    ].joined(separator: "\n"),
    isPlainText: false
)
expect(separatedRows.contains("<tbody><tr><td>Alpha</td><td>1</td></tr><tr><td>Beta</td><td>2</td></tr>"), "blank lines between data rows stay in one table")
expect(separatedRows.contains("<p>After</p>"), "separated row scanning stops at prose")

let crlfRows = QuickLookHTMLRenderer.document(
    title: "CRLF rows",
    markdown: "| Name | Count |\r\n\r\n| --- | ---: |\r\n\r\n| Alpha | 1 |\r\n\r\n| Beta | 2 |",
    isPlainText: false
)
expect(crlfRows.contains("<table>"), "CRLF blank lines do not prevent table parsing")
expect(crlfRows.contains("<tbody><tr><td>Alpha</td><td>1</td></tr><tr><td>Beta</td><td>2</td></tr>"), "CRLF-separated data rows stay in one table")
expect(!crlfRows.contains("<p>| Name | Count |</p>"), "CRLF table headers are not rendered as prose")

expect(html.contains("<h1 id=\"标题\">标题</h1>"), "ATX headings render")
expect(html.contains("&lt;script&gt;"), "raw HTML is escaped")
expect(html.contains("<strong>bold</strong>"), "bold renders")
expect(html.contains("<code>code</code>"), "inline code renders")
expect(html.contains("task-item"), "task lists render")
expect(html.contains("<blockquote>"), "quotes render")
expect(html.contains("<pre><code class=\"language-swift\">"), "fenced code preserves language")
expect(html.contains("<table>"), "tables render")
expect(html.contains("<td>Alpha</td>"), "blank-separated rows render after the separator table")
expect(html.contains("<td>Beta</td>"), "all rows after blank lines render")
expect(html.contains("<p>Paragraph after the separated table.</p>"), "table scanning stops at prose")
expect(html.contains("<span class=\"image-fallback\">Figure</span>"), "local images keep alt text")
expect(html.contains("<span class=\"image-fallback\">Bad</span>"), "unavailable images keep alt text")
expect(!html.contains("secret.png"), "traversal target never reaches HTML")
expect(html.contains("Inline <span class=\"math-inline\">x<sup>2</sup></span> formula."), "inline formulas render superscripts")
expect(!html.contains("$x^2$"), "inline formulas do not expose raw delimiters")
expect(html.contains("<span class=\"math-inline\">α<sub>1</sub> × β<sup>2n</sup></span>"), "inline formulas render common symbols and subscripts")
expect(html.contains("script-src 'none'"), "CSP disables scripts")

let linked = QuickLookHTMLRenderer.document(
    title: "Index",
    markdown: """
    # Section 章节
    # Section 章节
    [跳转](#Section-%E7%AB%A0%E8%8A%82) [资料](资料/)
    [危险](javascript:alert) [程序](Test.app/) [远程](//server/test.md)
    [会议](会议记录/第一 次.md) [上级](../a_b_c%20d.MARKDOWN#intro)
    [网页](https://example.org/x.md) [应用](tool:foo.md) [脚本](run.sh)
    ![图](image.md) `[示例](example.md)` [远端](file://server/test.md)
    """,
    isPlainText: false, sourceURL: URL(fileURLWithPath: "/tmp/docs/index.md")
)
expect(linked.contains("会议 <code class=\"path\">/tmp/docs/会议记录/第一 次.md</code>"), "copyable local path")
expect(linked.contains("/tmp/a_b_c d.MARKDOWN"), "parent paths and encoded spaces")
expect(linked.contains(">https://example.org/x.md</code>"), "web address")
expect(linked.contains(">/tmp/docs/资料</code>"), "folder path")
expect(!linked.contains("<aside") && !linked.contains("右键点按路径或网址"), "preview starts with document content")
expect(linked.components(separatedBy: "<code class=\"path\">").count == 5, "only supported external destinations")
expect(linked.contains("href=\"#section-章节\"") && linked.contains("id=\"section-章节\"") && linked.contains("id=\"section-章节-1\""), "heading links and duplicate headings")
expect(linked.components(separatedBy: "<a ").count == 2, "only anchors are active")

let plain = QuickLookHTMLRenderer.document(
    title: "Text",
    markdown: "<script>alert(1)</script>",
    isPlainText: true
)
expect(plain.contains("<pre class=\"plain-text\">"), "plain text uses a preformatted document")
expect(plain.contains("&lt;script&gt;"), "plain text escapes HTML")

expect(QuickLookHTMLRenderer.errorPage("too large").contains("too large"), "error pages preserve the reason")
expect(QuickLookHTMLRenderer.errorPage("too large").contains("script-src 'none'"), "error pages disable scripts")
expect(QuickLookHTMLRenderer.errorPage("too large").contains("script-src 'none'"), "error pages use the secure CSP")
print("PASS")
