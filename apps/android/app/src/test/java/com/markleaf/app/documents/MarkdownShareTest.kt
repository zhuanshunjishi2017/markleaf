package com.markleaf.app.documents

import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MarkdownShareTest {
    @get:Rule val cache = TemporaryFolder()

    @Test fun sharesIndependentUtf8Snapshots() {
        val first = MarkdownShare.write(cache.root, "会议.记录.md", "# 内容\n")
        val next = MarkdownShare.write(cache.root, "会议.记录.md", "**修改**")
        assertEquals("会议.记录.md", first.name)
        assertNotEquals(first, next)
        assertEquals("# 内容\n", first.readText())
        assertEquals("**修改**", next.readText())
    }

    @Test fun confinesUnnamedAndPlainTextDocumentsToShareCache() {
        val file = MarkdownShare.write(cache.root, "../../未命名.txt", "")
        assertEquals("未命名.md", file.name)
        assertEquals(cache.root.resolve("markdown-share").canonicalFile, file.canonicalFile.parentFile.parentFile)
        assertEquals("未命名.md", MarkdownShare.write(cache.root, "未命名", "a").name)
    }
}
