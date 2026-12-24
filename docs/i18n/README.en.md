# MarkLeaf

[简体中文](../../README.md) | [日本語](../../docs/i18n/README.ja.md) | [繁體中文](../../docs/i18n/README.zh-TW.md)

MarkLeaf is a Markdown editor for Windows, macOS, Linux, Android and VS Code. Write visually and switch to source to inspect the Markdown. All five editions share the same editor core.

[Latest release](https://github.com/zhuanshunjishi2017/markleaf/releases/latest) · [Demo](../../docs/media/MarkLeaf-功能演示.mp4) · [VS Code](../../apps/vscode/README.md)

## Screenshot

![MarkLeaf showing several typography styles in light mode](../media/screenshot-light.png)

## Features

- **Write** with an outline, tables, footnotes, alerts, LaTeX equations and Mermaid diagrams.
- **Read** with independent typography and color settings. Switch to a dark palette without changing fonts or spacing.
- **Export** HTML, PDF or PNG/JPEG images. Override the HTML title or let MarkLeaf use the YAML `title`, first H1 or filename, in that order. Long images split at block boundaries when possible.
- **Share** a Markdown file with your latest edits from the Android share sheet.

## Platform Support

| Platform | Technology |
| --- | --- |
| [Windows](../../apps/windows/) | C# · .NET 10 · WinForms · WebView2 |
| [macOS](../../apps/macos/) | Swift · AppKit · WKWebView |
| [Linux](../../apps/linux/) | Rust · GTK4 · libadwaita · WebKitGTK 6.0 |
| [Android](../../apps/android/) | Kotlin · Jetpack Compose · WebView |
| [VS Code](../../apps/vscode/) | TypeScript · CustomTextEditorProvider · Webview |

## Repository layout

- [`apps/`](../../apps/) — Applications and extension
- [`packages/`](../../packages/) — Shared editor, typography, fonts and icons
- [`docs/`](../../docs/) — Architecture, translations and demo
- [`tests/fixtures/`](../../tests/fixtures/) — Shared test fixtures

[Shared editor architecture](../../docs/architecture/kernel-boundaries.md) · [editor-core](../../packages/editor-core/) · [editor-web](../../packages/editor-web/) · [styles](../../packages/styles/)

## Build and Run

Node.js 22.12+ · Corepack · pnpm 11.9.0

### Web Frontend Editor

`editor-web` depends on `editor-core` through `link:`,
so the kernel's own dependencies must be installed first for the symlink to work:

```bash
corepack pnpm install:editor-web
corepack pnpm build:editor-web
```

The frontend is written to `packages/editor-web/dist`; its `kernel/` directory contains the unchanged shared renderer distribution.

Run tests separately: `corepack pnpm test:editor-web` for the native host protocol, and `corepack pnpm test:editor-core` for shared kernel contracts.

### Windows

[.NET 10 · x64 / ARM64](../../apps/windows/README.md)

```powershell
dotnet run --project apps/windows/MarkLeaf/MarkLeaf.csproj
```

### macOS

[Xcode · Apple Silicon](../../apps/macos/README.md)

```bash
./apps/macos/script/build_and_run.sh
```

### Linux

[GTK4 · WebKitGTK · AppImage · DEB · RPM · Flatpak](../../apps/linux/README.md)

### Android

[JDK 21 · Android SDK 36](../../apps/android/README.md)

```bash
cd apps/android
./gradlew :app:assembleDebug
```

### VS Code Extension

VS Code ≥ 1.120 · [VSIX](../../apps/vscode/README.md)

```bash
corepack pnpm install:vscode
corepack pnpm package:vscode
```

## License

The application is licensed under the MIT License. See [LICENSE](../../LICENSE).

[fcz](https://github.com/zhuanshunjishi2017) & [NaBian](https://github.com/Na-Bian)
