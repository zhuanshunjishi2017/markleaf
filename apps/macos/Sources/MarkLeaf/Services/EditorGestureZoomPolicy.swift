import AppKit

enum EditorGestureZoomPolicy {
    /// WebKit reports the scale relative to the start of the current pinch.
    static func pinchZoom(startPercent: Int, scale: Double) -> Int {
        Int(min(200, max(50, Double(startPercent) * scale)).rounded())
    }

    /// Some touch-display drivers send precise Control-wheel events without a phase.
    static func isGestureScroll(_ isPrecise: Bool, phase: NSEvent.Phase) -> Bool {
        isPrecise && phase.intersection([.ended, .cancelled]).isEmpty
    }

    static func controlWheelDelta(_ delta: Double, phase: NSEvent.Phase) -> Double? {
        guard delta != 0, phase.intersection([.ended, .cancelled]).isEmpty else { return nil }
        return delta
    }
}
