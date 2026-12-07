package com.markleaf.app.ui

/** 选择工具条按语义上下文组装条目时的取舍。 */
object SelectionToolbarPolicy {
    /** 代码块选区要不要列出「格式化代码块」。
     *
     *  列出来就得点得动。安卓只能用内置的 Prettier 格式化，别的语言点了也只会失败，
     *  所以按编辑器报回的命令状态过滤：命令可用才列。只读文档里这个命令不可用，同样不列。 */
    fun listsFormatCodeBlock(actions: Map<String, Pair<Boolean, Boolean>>): Boolean {
        return actions["formatCodeBlock"]?.first == true
    }
}
