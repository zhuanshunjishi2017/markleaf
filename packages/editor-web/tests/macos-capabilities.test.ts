import { describe, expect, it } from 'vitest'
import { resolveNativeCapabilities } from '../src/native-capabilities'

describe('macOS host capabilities', () => {
  it('leaves wheel zoom to the WKWebView subclass', () => {
    const capabilities = resolveNativeCapabilities('macOS')
    // macOS 宿主的 WKWebView 子类接管修饰键滚轮；前端不再装非 passive 监听器，
    // 让普通滚动留在 WebKit 的异步滚动快路径上。
    expect(capabilities.installsFrontendWheelHandler).toBe(false)
    expect(capabilities.primaryActivationModifier).toBe('meta')
    expect(capabilities.imageCaptureMode).toBe('scroll')
  })
})
