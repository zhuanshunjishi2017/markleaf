import { describe, expect, it } from 'vitest'
import { resolveNativeCapabilities } from '../src/native-capabilities'

describe('macOS host capabilities', () => {
  it('leaves wheel zoom to the WKWebView subclass', () => {
    const capabilities = resolveNativeCapabilities('macOS')
    // 触屏显示器上的捏合在 WebKit 里表现为 Control+滚轮；macOS 宿主的 WKWebView
    // 子类已经接管这类事件，前端再装一个非 passive 监听器只会吞掉捏合。
    expect(capabilities.installsFrontendWheelHandler).toBe(false)
    expect(capabilities.primaryActivationModifier).toBe('meta')
    expect(capabilities.imageCaptureMode).toBe('scroll')
  })
})
