package com.markleaf.app.export

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** 导出控制器纯逻辑契约（spec §5）。 */
class ExportControllerTest {

    @Test
    fun htmlTitleIsSeparateFromFilenameAndPdf() {
        val options = ExportOptions(format = ExportFormat.HTML, webTitle = "Custom")
        val html = Json.parseToJsonElement(ExportController.htmlRequest("notes.v2.md", options)).jsonObject
        assertEquals("notes.v2", html["title"]!!.jsonPrimitive.content)
        assertEquals("Custom", html["webTitle"]!!.jsonPrimitive.content)
        val pdf = ExportController.htmlRequest("notes.v2.md", options.copy(format = ExportFormat.PDF))
        assertTrue("webTitle" !in Json.parseToJsonElement(pdf).jsonObject)
    }

    @Test
    fun `preview and export requests retain selected style pagination and escaped title`() {
        val request = Json.parseToJsonElement(ExportController.htmlRequest(
            "A \"quoted\" title\nnext line",
            ExportOptions(format = ExportFormat.PDF, styleId = "sans", keepTablesTogether = false),
            ":root { --bg-primary: white; }",
        )).jsonObject
        assertEquals("pdf", request["format"]!!.jsonPrimitive.content)
        assertEquals("sans", request["style"]!!.jsonPrimitive.content)
        assertEquals("A \"quoted\" title\nnext line", request["title"]!!.jsonPrimitive.content)
        assertEquals("false", request["keepTablesTogether"]!!.jsonPrimitive.content)
        assertEquals(":root { --bg-primary: white; }", request["colorSchemeCss"]!!.jsonPrimitive.content)
    }

    @Test
    fun `pdf requests carry title page and custom header footer`() {
        val request = Json.parseToJsonElement(ExportController.htmlRequest(
            "报告",
            ExportOptions(
                format = ExportFormat.PDF,
                headerPresetId = "title-left",
                footerPresetId = "custom",
                footerCustom = "内部 · {page}/{pages}",
            ),
        )).jsonObject
        assertEquals("<span style=\"display:block;text-align:left\">报告</span>", request["header"]!!.jsonPrimitive.content)
        assertTrue(request["footer"]!!.jsonPrimitive.content.contains("markleaf-page-number"))
        assertTrue(request["footer"]!!.jsonPrimitive.content.contains("markleaf-page-total"))
    }

    // ---- 文件名清洗（与 Windows saveName 同规则）----

    @Test
    fun `strips illegal filename characters`() {
        assertEquals("报告最终", ExportController.sanitizeFileName("报告:最终"))
        assertEquals("abc", ExportController.sanitizeFileName("a\\b/c"))
        // 星号不在 Windows 非法集？在 —— GetInvalidFileNameChars 含 *；期望剔除
        assertEquals("问题", ExportController.sanitizeFileName("问题*"))
    }

    @Test
    fun `strips quotes and truncates to 64`() {
        assertEquals("我的文件", ExportController.sanitizeFileName("我的\"文?件"))
        assertEquals(64, ExportController.sanitizeFileName("长".repeat(80)).length)
    }

    @Test
    fun `empty result falls back to document`() {
        assertEquals("document", ExportController.sanitizeFileName("???"))
        assertEquals("document", ExportController.sanitizeFileName(""))
    }

    @Test
    fun `trims trailing dots and spaces`() {
        assertEquals("note", ExportController.sanitizeFileName("note. "))
    }

    // ---- 导出选项 ----

    @Test
    fun `html options carry no paper settings`() {
        val options = ExportOptions(format = ExportFormat.HTML)
        assertTrue(options.paperSize == null)
        assertTrue(options.printFriendly is Boolean)
    }

    @Test
    fun `pdf options default a4 portrait`() {
        val options = ExportOptions(format = ExportFormat.PDF)
        assertEquals("A4", options.paperSize)
        assertEquals(false, options.landscape)
    }

    // ---- 打印属性参数 ----

    @Test
    fun `job name uses sanitized document name`() {
        assertEquals("MarkLeaf 报告", ExportController.jobName("报告"))
        assertTrue(ExportController.jobName("a/b").endsWith("b"))
    }
}
