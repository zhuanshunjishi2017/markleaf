# MarkLeaf for macOS

macOS 版使用 Swift、AppKit 和 WKWebView。请在安装了 Xcode 和 Node.js 的 Mac 上开发，项目依赖见 [Package.swift](Package.swift)。

## 本地运行

在仓库根目录执行以下命令，脚本会准备编辑器资源、编译应用并启动 MarkLeaf。

```bash
./apps/macos/script/build_and_run.sh
```

应用输出到 `apps/macos/dist/MarkLeaf.app`。主程序位于 [Sources/MarkLeaf](Sources/MarkLeaf/)，[Samples](Samples/) 中的示例也供 Android 构建使用。修改共享文案后，运行 `corepack pnpm check:linux-l10n` 检查 Linux 翻译表是否同步。

## 打包

```bash
./apps/macos/script/release/package.sh
```

默认产物目录为 `apps/macos/dist/release/`，包含 Apple Silicon 应用压缩包、DMG、调试符号和校验和。若已对当前源码执行 `corepack pnpm build:products`，可设置 `MARKLEAF_USE_BUILT_EDITOR_WEB=1` 复用前端产物。
