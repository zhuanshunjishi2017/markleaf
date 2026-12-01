// 未命名文档的序号与命名(对齐 macOS TabStore.nextUntitledSequence)。
//
// macOS 端每个窗口会话持有单调递增的未命名计数器,新建的未命名文档标题为
// 「未命名 N」,关闭后的序号不复用。Linux 宿主的会话清单只保存有路径的标签,
// 未命名文档不跨重启恢复,序号每次启动从 1 开始。

/// 分配下一个未命名序号:取窗口计数与当前已打开的未命名文档最大序号中的
/// 较大者加一。正常路径下计数已覆盖一切;标签被移入其他窗口后,目标窗口的
/// 计数可能落后于该标签的序号,此时按已打开的最大序号续号,避免同窗口内重号。
pub fn next_sequence(counter: u32, open_max: Option<u32>) -> u32 {
    counter.max(open_max.unwrap_or(0)).saturating_add(1)
}

/// 未命名文档的显示名:「<base> <序号>」;缺少序号时退回 base。
pub fn display_name(base: &str, sequence: Option<u32>) -> String {
    match sequence {
        Some(sequence) => format!("{base} {sequence}"),
        None => base.to_string(),
    }
}
