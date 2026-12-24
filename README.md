# MarkLeaf

[English](./docs/i18n/README.en.md) | [日本語](./docs/i18n/README.ja.md) | [繁體中文](./docs/i18n/README.zh-TW.md)

MarkLeaf 是一款 Markdown 编辑器。在可视化模式下写作，随时切换到源码检查标记。桌面端、Android 和 VS Code 扩展共享编辑内核。

[下载稳定版](https://github.com/zhuanshunjishi2017/markleaf/releases/latest) · [功能演示](./docs/media/MarkLeaf-功能演示.mp4) · [VS Code](./apps/vscode/README.md)

## 应用截图

![MarkLeaf 浅色主题下的多种排版样式](./docs/media/screenshot-light.png)

## 功能介绍

- **写作**　使用标题大纲浏览长文，编辑表格、脚注、提示框、LaTeX 公式和 Mermaid 图表。
- **排版**　独立选择排版样式和颜色主题。例如，白天使用浅色网页样式，晚上切换到深色而保留原来的字体和间距。
- **导出**　生成 HTML、PDF 或 PNG/JPEG 长图。网页标题可手动修改，默认依次取 YAML 中的 `title`、首个一级标题或文件名。长图优先在内容块之间切分。
- **移动端**　在 Android 上通过系统选择器打开文件或文件夹，通过系统分享面板发送包含最新修改的 Markdown 文件。

## 平台支持

| 平台 | 技术栈 |
| --- | --- |
| [Windows](./apps/windows/) | C# · .NET 10 · WinForms · WebView2 |
| [macOS](./apps/macos/) | Swift · AppKit · WKWebView |
| [Linux](./apps/linux/) | Rust · GTK4 · libadwaita · WebKitGTK 6.0 |
| [Android](./apps/android/) | Kotlin · Jetpack Compose · WebView |
| [VS Code](./apps/vscode/) | TypeScript · CustomTextEditorProvider · Webview |

## 仓库结构

- [`apps/`](./apps/) — 各平台应用与扩展
- [`packages/`](./packages/) — 共享内核、排版、字体与图标
- [`docs/`](./docs/) — 架构说明、译本与演示
- [`tests/fixtures/`](./tests/fixtures/) — 跨平台测试样本

[共享内核与平台边界](./docs/architecture/kernel-boundaries.md) · [editor-core](./packages/editor-core/) · [editor-web](./packages/editor-web/) · [styles](./packages/styles/)

## 构建与运行

Node.js 22.12+ · Corepack · pnpm 11.9.0

### Web 前端编辑器

`editor-web` 以 `link:` 依赖 `editor-core`，
内核依赖须先安装，符号链接才可用：

```bash
corepack pnpm install:editor-web
corepack pnpm build:editor-web
```

前端产物位于 `packages/editor-web/dist`；目录内的 `kernel/` 是统一构建后复制的渲染内核。

测试单独执行：原生宿主协议使用 `corepack pnpm test:editor-web`，共享内核契约使用 `corepack pnpm test:editor-core`。

### Windows

[.NET 10 · x64 / ARM64](./apps/windows/README.md)

```powershell
dotnet run --project apps/windows/MarkLeaf/MarkLeaf.csproj
```

### macOS

[Xcode · Apple Silicon](./apps/macos/README.md)

```bash
./apps/macos/script/build_and_run.sh
```

### Linux

[GTK4 · WebKitGTK · AppImage · DEB · RPM · Flatpak](./apps/linux/README.md)

### Android

[JDK 21 · Android SDK 36](./apps/android/README.md)

```bash
cd apps/android
./gradlew :app:assembleDebug
```

### VS Code 扩展

VS Code ≥ 1.120 · [VSIX](./apps/vscode/README.md)

```bash
corepack pnpm install:vscode
corepack pnpm package:vscode
```

## 许可证

应用采用 MIT 许可证。见 [LICENSE](./LICENSE)。

[fcz](https://github.com/zhuanshunjishi2017) & [NaBian](https://github.com/Na-Bian)
