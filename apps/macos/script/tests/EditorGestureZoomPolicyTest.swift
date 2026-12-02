import Foundation

func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    guard condition() else {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

func gesture(_ phase: EditorGestureZoomEvent.Phase,
             magnification: Double = 0,
             scrollingDeltaY: Double = 0) -> EditorGestureZoomEvent {
    EditorGestureZoomEvent(phase: phase, magnification: magnification, scrollingDeltaY: scrollingDeltaY)
}

// 双指捏合：开始时只收到一次零增量，必须忽略；之后的增量逐帧交给缩放。
expect(EditorGestureZoomPolicy.magnificationDelta(for: gesture(.began)) == nil,
       "the zero-delta magnify event that opens a pinch must not zoom")
expect(EditorGestureZoomPolicy.magnificationDelta(for: gesture(.began, magnification: 0.02)) == 0.02,
       "a pinch that starts with a real delta should zoom on its first frame")
expect(EditorGestureZoomPolicy.magnificationDelta(for: gesture(.changed, magnification: -0.03)) == -0.03,
       "pinch-in should report a negative delta")
expect(EditorGestureZoomPolicy.magnificationDelta(for: gesture(.ended)) == nil,
       "the pinch end event carries no delta and must not zoom")
expect(EditorGestureZoomPolicy.magnificationDelta(for: gesture(.cancelled, magnification: 0.01)) == nil,
       "a cancelled pinch must not zoom")
expect(EditorGestureZoomPolicy.magnificationDelta(for: gesture(.none, magnification: 0.05)) == nil,
       "magnify without a gesture phase must not zoom")

// Control+滚轮（旧式捏合等价物）：阶段开始、有增量时才缩放。
expect(EditorGestureZoomPolicy.controlWheelDelta(for: gesture(.began, scrollingDeltaY: 4)) == 4,
       "control-wheel during a started gesture should zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(for: gesture(.changed, scrollingDeltaY: -2)) == -2,
       "control-wheel should keep the scroll direction for zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(for: gesture(.began)) == nil,
       "a zero-delta control-wheel event must not zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(for: gesture(.ended, scrollingDeltaY: 3)) == nil,
       "the end event of a control-wheel gesture must not zoom")
expect(EditorGestureZoomPolicy.controlWheelDelta(for: gesture(.none, scrollingDeltaY: 3)) == 3,
       "a mouse wheel without a gesture phase still zooms by its whole-step delta")

// 手势与鼠标滚轮的区分：只有带阶段的平滑滚动才是捏合；鼠标滚轮没有阶段。
expect(EditorGestureZoomPolicy.isGestureScroll(true, phase: .changed),
       "a precise scroll with a gesture phase is a pinch")
expect(EditorGestureZoomPolicy.isGestureScroll(true, phase: .began),
       "the opening frame of a pinch is a gesture")
expect(!EditorGestureZoomPolicy.isGestureScroll(true, phase: .none),
       "a precise scroll without a phase is a mouse wheel, not a pinch")
expect(!EditorGestureZoomPolicy.isGestureScroll(false, phase: .changed),
       "a non-precise wheel is a mouse wheel even if it reports a phase")

print("PASS")
