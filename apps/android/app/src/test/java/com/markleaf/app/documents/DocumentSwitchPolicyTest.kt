package com.markleaf.app.documents

import com.markleaf.app.bridge.HostMessage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DocumentSwitchPolicyTest {
    private val policy = DocumentSwitchPolicy()

    @Test
    fun `first handshake load is not a switch`() {
        // 启动时还没有文档显示：第一份 LoadDocument 直接发出，不进入过渡
        assertTrue(policy.offer(load("a"), documentDisplayed = false))
        assertEquals(DocumentSwitchPolicy.Phase.Idle, policy.phase)
        assertTrue(policy.onOutFinished().isEmpty())
    }

    @Test
    fun `replacing a shown document holds the load until the old one has faded out`() {
        assertFalse(policy.offer(load("b"), documentDisplayed = true))
        assertEquals(DocumentSwitchPolicy.Phase.Leaving, policy.phase)

        assertEquals(listOf(load("b")), policy.onOutFinished())
        assertEquals(DocumentSwitchPolicy.Phase.Waiting, policy.phase)
        // 只放行一次
        assertTrue(policy.onOutFinished().isEmpty())
    }

    @Test
    fun `commands queued behind the held load are released after it`() {
        val command = HostMessage.SetDocumentType(documentId = "b", revision = 0)
        assertFalse(policy.offer(load("b"), documentDisplayed = true))
        // 载入之后排队的命令也扣住：不能先于新文档到达前端
        assertFalse(policy.offer(command, documentDisplayed = true))

        assertEquals(listOf(load("b"), command), policy.onOutFinished())
        // 放行之后到达的命令不再扣
        assertTrue(policy.offer(command, documentDisplayed = true))
    }

    @Test
    fun `new document fades in only after the load it is waiting for`() {
        policy.offer(load("b"), documentDisplayed = true)
        // 淡出还没结束就到的回执不算数
        assertFalse(policy.onDocumentLoaded("b"))
        assertEquals(DocumentSwitchPolicy.Phase.Leaving, policy.phase)

        policy.onOutFinished()
        // 别的文档的回执不算数
        assertFalse(policy.onDocumentLoaded("other"))
        assertEquals(DocumentSwitchPolicy.Phase.Waiting, policy.phase)
        assertTrue(policy.onDocumentLoaded("b"))
        assertEquals(DocumentSwitchPolicy.Phase.Arriving, policy.phase)
        // 迟到或重复的回执不重复触发
        assertFalse(policy.onDocumentLoaded("b"))
    }

    @Test
    fun `a second load while waiting defers the fade-in until it has loaded`() {
        // 等待期间又换了一篇：前一篇的回执到了也不淡入，免得先看到它、再被硬切掉
        policy.offer(load("first"), documentDisplayed = true)
        policy.onOutFinished()
        assertFalse(policy.offer(load("second"), documentDisplayed = true))
        assertEquals(DocumentSwitchPolicy.Phase.Leaving, policy.phase)
        assertEquals(listOf(load("second")), policy.onOutFinished())

        assertFalse(policy.onDocumentLoaded("first"))
        assertEquals(DocumentSwitchPolicy.Phase.Waiting, policy.phase)
        assertTrue(policy.onDocumentLoaded("second"))
    }

    @Test
    fun `overlaying the same document waits for the overlay's own receipt`() {
        // 启动恢复：先打开文件，紧接着用快照内容覆盖同一篇。覆盖内容的回执才算数
        policy.offer(load("file"), documentDisplayed = true)
        policy.onOutFinished()
        assertFalse(policy.offer(load("file"), documentDisplayed = true))
        assertEquals(listOf(load("file")), policy.onOutFinished())
        assertTrue(policy.onDocumentLoaded("file"))
    }

    @Test
    fun `switching again mid-fade-in starts a fresh fade-out`() {
        policy.offer(load("b"), documentDisplayed = true)
        policy.onOutFinished()
        policy.onDocumentLoaded("b")
        assertEquals(DocumentSwitchPolicy.Phase.Arriving, policy.phase)

        assertFalse(policy.offer(load("c"), documentDisplayed = true))
        assertEquals(DocumentSwitchPolicy.Phase.Leaving, policy.phase)
        // 上一篇的回执在这期间到达也不该让屏幕淡入——新文档还没发出去
        assertFalse(policy.onDocumentLoaded("c"))
        assertEquals(listOf(load("c")), policy.onOutFinished())
        assertTrue(policy.onDocumentLoaded("c"))
    }

    @Test
    fun `fade-in ends back in idle`() {
        policy.offer(load("b"), documentDisplayed = true)
        policy.onOutFinished()
        policy.onDocumentLoaded("b")
        policy.onInFinished()
        assertEquals(DocumentSwitchPolicy.Phase.Idle, policy.phase)

        // 空闲时的回执、非载入消息都不改变状态
        assertFalse(policy.onDocumentLoaded("b"))
        assertTrue(policy.offer(HostMessage.SetDocumentType(documentId = "x", revision = 0), documentDisplayed = true))
        assertEquals(DocumentSwitchPolicy.Phase.Idle, policy.phase)
    }

    private fun load(id: String): HostMessage.LoadDocument =
        HostMessage.LoadDocument(documentId = id, revision = 0, payload = HostMessage.LoadDocument.LoadDocumentPayload())
}
