enum EditorScrollWheelRoute: Equatable {
    case scroll
    case commandZoom
    case pinchZoom
}

enum EditorScrollWheelRoutingPolicy {
    /// `gesture` 表示这个滚轮事件来自手势阶段（触控板捏合、触屏捏合），
    /// 只有这类带 Control 的事件才是缩放；物理 Control 键 + 鼠标滚轮仍是滚动，
    /// 否则在编辑器上按住 Control 滚动就完全滚不动了。
    static func route(command: Bool, control: Bool, gesture: Bool) -> EditorScrollWheelRoute {
        if command {
            return .commandZoom
        }
        if control && gesture {
            return .pinchZoom
        }
        return .scroll
    }
}
