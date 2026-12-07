package com.markleaf.app.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SelectionToolbarPolicyTest {
    @Test
    fun formatIsListedWhenTheEditorCanFormatTheBlock() {
        assertTrue(SelectionToolbarPolicy.listsFormatCodeBlock(mapOf("formatCodeBlock" to (true to false))))
    }

    @Test
    fun formatIsNotListedWhenTheEditorReportsItUnavailable() {
        // 语言不支持、文档只读，编辑器都报回「不可用」：这时不列一条点不动的命令
        assertFalse(SelectionToolbarPolicy.listsFormatCodeBlock(mapOf("formatCodeBlock" to (false to false))))
    }

    @Test
    fun formatIsNotListedBeforeTheEditorReportsAnyState() {
        assertFalse(SelectionToolbarPolicy.listsFormatCodeBlock(emptyMap()))
    }
}
