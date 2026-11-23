import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vitest/config'
import type { Plugin } from 'vite'
import { katexWoff2Only, katexSelfContainedCss, sharedRendererDistribution } from '@markleaf/editor-core/build'

// dev-fakehost.js 只服务浏览器开发页（?fakehost）。宿主环境既不提供 /src/
// 路径，发布产物却一直带着这条 <script>：macOS/Windows/Linux/Android 每次启动
// 都先对它发一次必然失败的请求。构建时移除该标签，开发服务器保持不变。
function stripDevFakehost(): Plugin {
  const tag = /\s*<script src="\/src\/dev-fakehost\.js"><\/script>/
  return {
    name: 'markleaf-strip-dev-fakehost',
    apply: 'build',
    transformIndexHtml(html) {
      return html.replace(tag, '')
    },
  }
}

// macOS 与 Windows 宿主消费本包产物；VS Code 扩展的 webview 由
// apps/vscode/webview 独立构建，二者共享 @markleaf/editor-core。
export default defineConfig(({ mode }) => ({
  base: './',
  plugins: [
    stripDevFakehost(),
    mode === 'test' ? [katexWoff2Only(), katexSelfContainedCss()] : [sharedRendererDistribution()],
  ],
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    // 发布包不携带调试映射文件；开发调试可通过临时覆盖此项开启。
    sourcemap: false,
    chunkSizeWarningLimit: 550,
  },
  test: {
    alias: [{ find: /^@markleaf\/editor-core$/, replacement: fileURLToPath(new URL('../editor-core/src/index.ts', import.meta.url)) }],
    environment: 'jsdom',
    setupFiles: ['./vitest.setup.ts'],
    // 每条用例都要在 jsdom 里引导完整编辑器，慢机器或并行负载下默认 5s 会抖动超时。
    testTimeout: 30_000,
  },
}))
