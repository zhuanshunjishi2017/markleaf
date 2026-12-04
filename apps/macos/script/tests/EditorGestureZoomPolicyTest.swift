import AppKit

func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    guard condition() else {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

expect(EditorGestureZoomPolicy.pinchZoom(startPercent: 150, scale: 1.25) == 188,
       "pinch scale must multiply the starting document zoom instead of adding percentage points")
expect(EditorGestureZoomPolicy.pinchZoom(startPercent: 100, scale: 0.8) == 80,
       "a pinch inward must shrink the document below its default size")
expect(EditorGestureZoomPolicy.pinchZoom(startPercent: 75, scale: 0.5) == 50,
       "pinch zoom respects the minimum document scale")
expect(EditorGestureZoomPolicy.pinchZoom(startPercent: 150, scale: 1.5) == 200,
       "pinch zoom respects the maximum document scale")

// Control+滚轮（旧式捏合等价物）：阶段开始、有增量时才缩放。
expect(EditorGestureZoomPolicy.controlWheelDelta(4, phase: .began) == 4,
       "control-wheel during a started gesture should zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(-2, phase: .changed) == -2,
       "control-wheel should keep the scroll direction for zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(0, phase: .began) == nil,
       "a zero-delta control-wheel event must not zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(3, phase: .ended) == nil,
       "the end event of a control-wheel gesture must not zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(3, phase: []) == 3,
       "a phase-less touch-display pinch still zooms by its delta")

// 触控显示器的精确 Control+滚轮可能没有 phase，仍需进入捏合路径。
expect(EditorGestureZoomPolicy.isGestureScroll(true, phase: .changed),
       "a precise scroll with a gesture phase is a pinch")
expect(EditorGestureZoomPolicy.isGestureScroll(true, phase: .began),
       "the opening frame of a pinch is a gesture")
expect(EditorGestureZoomPolicy.isGestureScroll(true, phase: []),
       "a precise Control-wheel pinch from a touch display may omit its phase")
expect(!EditorGestureZoomPolicy.isGestureScroll(false, phase: .changed),
       "a non-precise wheel is a mouse wheel even if it reports a phase")

print("PASS")
