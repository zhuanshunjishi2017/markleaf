# MarkLeaf

[简体中文](../../README.md) | [English](../../docs/i18n/README.en.md) | [日本語](../../docs/i18n/README.ja.md)

MarkLeaf 是一款 Markdown 編輯器。以視覺化模式寫作，隨時切換至原始碼檢查標記。桌面版、Android 和 VS Code 擴充功能共用編輯核心。

[下載穩定版](https://github.com/zhuanshunjishi2017/markleaf/releases/latest) · [功能示範](../../docs/media/MarkLeaf-功能演示.mp4) · [VS Code](../../apps/vscode/README.md)

## 應用程式截圖

![MarkLeaf 淺色主題下的多種排版樣式](../media/screenshot-light.png)

## 功能介紹

- **寫作**　透過大綱瀏覽長文，編輯表格、註腳、提示框、LaTeX 公式及 Mermaid 圖表。
- **排版**　排版樣式與配色可分開設定。切換深色主題時，字型與間距保持不變。
- **匯出**　支援 HTML、PDF 和 PNG/JPEG 長圖。網頁標題可自訂，預設依序採用 YAML 的 `title`、第一個一級標題或檔名。長圖會盡量在內容區塊之間分割。
- **分享**　在 Android 上透過系統分享面板傳送包含最新修改的 Markdown 檔案。

## 平台支援

| 平台 | 技術架構 |
| --- | --- |
| [Windows](../../apps/windows/) | C# · .NET 10 · WinForms · WebView2 |
| [macOS](../../apps/macos/) | Swift · AppKit · WKWebView |
| [Linux](../../apps/linux/) | Rust · GTK4 · libadwaita · WebKitGTK 6.0 |
| [Android](../../apps/android/) | Kotlin · Jetpack Compose · WebView |
| [VS Code](../../apps/vscode/) | TypeScript · CustomTextEditorProvider · Webview |

## 儲存庫結構

- [`apps/`](../../apps/) — 各平台應用程式與擴充功能
- [`packages/`](../../packages/) — 共用核心、排版、字型與圖示
- [`docs/`](../../docs/) — 架構說明、翻譯與示範
- [`tests/fixtures/`](../../tests/fixtures/) — 跨平台測試資料

[共用核心與平台分工](../../docs/architecture/kernel-boundaries.md) · [editor-core](../../packages/editor-core/) · [editor-web](../../packages/editor-web/) · [styles](../../packages/styles/)

## 建置與執行

Node.js 22.12+ · Corepack · pnpm 11.9.0

### Web 前端編輯器

`editor-web` 以 `link:` 依賴 `editor-core`，
核心依賴須先安裝，符號連結才可用：

```bash
corepack pnpm install:editor-web
corepack pnpm build:editor-web
```

前端產物位於 `packages/editor-web/dist`，其中 `kernel/` 是統一建置後原樣複製的渲染核心。

測試單獨執行：原生宿主協定使用 `corepack pnpm test:editor-web`，共享核心契約使用 `corepack pnpm test:editor-core`。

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

### VS Code 擴充功能

VS Code ≥ 1.120 · [VSIX](../../apps/vscode/README.md)

```bash
corepack pnpm install:vscode
corepack pnpm package:vscode
```

## 授權條款

應用採用 MIT 授權條款。見 [LICENSE](../../LICENSE)。

[fcz](https://github.com/zhuanshunjishi2017) & [NaBian](https://github.com/Na-Bian)
