/// 触控板手势缩放的统一入口策略。
///
/// `magnify`（双指捏合）在开始阶段只报告一次 `magnification == 0`，随后才给出增量；
/// 把这次零增量当成一次缩放会让捏合在刚开始时被吞掉。`scrollWheel` 上带 Control 的
/// 事件是旧式触控板「捏合」的等价物，只在阶段已开始、且确实有增量时才交给缩放。
enum EditorGestureZoomPolicy {
    static func magnificationDelta(for event: EditorGestureZoomEvent) -> Double? {
        switch event.phase {
        case .began, .changed:
            guard event.magnification != 0 else { return nil }
            return event.magnification
        case .ended, .cancelled, .none:
            // 手势收尾事件不带增量；零增量的 `magnify` 也不能驱动缩放。
            return nil
        }
    }

    static func controlWheelDelta(for event: EditorGestureZoomEvent) -> Double? {
        switch event.phase {
        case .began, .changed, .none:
            guard event.scrollingDeltaY != 0 else { return nil }
            return event.scrollingDeltaY
        case .ended, .cancelled:
            // 收尾事件不带增量，不应再触发一次缩放。
            return nil
        }
    }
}

/// `NSEvent` 中与缩放手势相关的字段；测试可以脱离 AppKit 构造。
struct EditorGestureZoomEvent {
    enum Phase: Equatable {
        case began
        case changed
        case ended
        case cancelled
        case none
    }

    var phase: Phase
    var magnification: Double
    var scrollingDeltaY: Double
}
