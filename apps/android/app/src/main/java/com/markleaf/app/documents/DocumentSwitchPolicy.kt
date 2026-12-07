package com.markleaf.app.documents

import com.markleaf.app.bridge.HostMessage

/** 文档切换过渡的时序。把一篇已经显示在屏幕上的文档换成另一篇时分三段：
 *
 *  1. 淡出（Leaving）：旧文档让位。这期间到达的宿主消息一律扣住——新文档的 LoadDocument
 *     必须等旧文档看不见了再下发，否则新内容会在半透明时顶上来。扣的是整批消息，
 *     紧跟其后的命令不会先于它到达前端。
 *  2. 等待（Waiting）：扣住的消息已按原序发出，等最后下发的那篇文档回 documentLoaded。
 *  3. 淡入（Arriving）：新文档就位。淡入途中又开始下一次切换时，从当前透明度接着淡出。
 *
 *  首次握手时尚无文档显示，不算切换。本类不依赖 Compose / Android，动画由宿主按阶段驱动；
 *  所有方法都在主线程调用。 */
class DocumentSwitchPolicy {
    enum class Phase { Idle, Leaving, Waiting, Arriving }

    var phase: Phase = Phase.Idle
        private set

    private val held = mutableListOf<HostMessage>()

    /** 等待的那次回执对应的文档：只有它的 documentLoaded 才让新文档淡入。 */
    private var awaitedDocumentId: String? = null

    /** 宿主要发消息时调用：true = 立即发出，false = 已扣住（淡出结束后在 onOutFinished 放行）。 */
    fun offer(message: HostMessage, documentDisplayed: Boolean): Boolean {
        if (phase == Phase.Leaving || (message is HostMessage.LoadDocument && documentDisplayed)) {
            // 等待阶段又换了一篇：编辑区已经隐身，新一轮淡出在当前进度上立即结束（见 onOutFinished），
            // 淡入推迟到最新这篇载入之后。扣住的消息列表现成的是空的
            phase = Phase.Leaving
            held += message
            return false
        }
        return true
    }

    /** 淡出结束：放行扣住的消息（保持原序），进入等待。不在淡出阶段时没有可放行的。 */
    fun onOutFinished(): List<HostMessage> {
        if (phase != Phase.Leaving) return emptyList()
        phase = Phase.Waiting
        // 以最后一份载入为准：之前已经发出去、回执还没到的那篇不再触发淡入
        held.lastOrNull { it is HostMessage.LoadDocument }?.let { awaitedDocumentId = it.documentId }
        return held.toList().also { held.clear() }
    }

    /** 前端回执 documentLoaded。只有等待中的那篇文档的回执才让新文档淡入；
     *  被后一次切换顶替的那篇、迟到或重复的回执都不触发。 */
    fun onDocumentLoaded(documentId: String): Boolean {
        if (phase != Phase.Waiting || documentId != awaitedDocumentId) return false
        phase = Phase.Arriving
        return true
    }

    /** 淡入结束，回到空闲。 */
    fun onInFinished() {
        if (phase == Phase.Arriving) phase = Phase.Idle
    }
}
