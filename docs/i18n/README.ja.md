# MarkLeaf

[简体中文](../../README.md) | [English](../../docs/i18n/README.en.md) | [繁體中文](../../docs/i18n/README.zh-TW.md)

MarkLeaf は Windows、macOS、Linux、Android、VS Code で使える Markdown エディタです。ビジュアル編集とソース表示を切り替えられ、各版で同じ編集コアを使用しています。

[最新版をダウンロード](https://github.com/zhuanshunjishi2017/markleaf/releases/latest) · [デモ動画](../../docs/media/MarkLeaf-功能演示.mp4) · [VS Code](../../apps/vscode/README.md)

## スクリーンショット

![MarkLeaf のライトテーマと組版スタイルの比較](../media/screenshot-light.png)

## 機能紹介

- **執筆**　アウトラインで長文を移動し、表、脚注、アラート、LaTeX 数式、Mermaid 図を編集できます。
- **表示**　組版と配色は別々に設定できます。フォントや余白を保ったままダークテーマに切り替えられます。
- **書き出し**　HTML、PDF、PNG/JPEG に対応。HTML のタイトルは YAML の `title`、最初の H1、ファイル名の順で自動設定され、変更も可能です。長い画像はできるだけブロックの境界で分割します。
- **共有**　Android の共有シートから最新の編集内容を含む Markdown ファイルを送れます。

## プラットフォームサポート

| プラットフォーム | 技術構成 |
| --- | --- |
| [Windows](../../apps/windows/) | C# · .NET 10 · WinForms · WebView2 |
| [macOS](../../apps/macos/) | Swift · AppKit · WKWebView |
| [Linux](../../apps/linux/) | Rust · GTK4 · libadwaita · WebKitGTK 6.0 |
| [Android](../../apps/android/) | Kotlin · Jetpack Compose · WebView |
| [VS Code](../../apps/vscode/) | TypeScript · CustomTextEditorProvider · Webview |

## リポジトリ構成

- [`apps/`](../../apps/) — 各アプリと拡張機能
- [`packages/`](../../packages/) — 共通の編集コア、組版、フォント、アイコン
- [`docs/`](../../docs/) — 設計資料、翻訳、デモ
- [`tests/fixtures/`](../../tests/fixtures/) — 共通テストデータ

[編集コアの構成](../../docs/architecture/kernel-boundaries.md) · [editor-core](../../packages/editor-core/) · [editor-web](../../packages/editor-web/) · [styles](../../packages/styles/)

## ビルドと実行

Node.js 22.12+ · Corepack · pnpm 11.9.0

### Webフロントエンドエディタ

`editor-web` は `link:` で `editor-core` に依存するため、
シンボリックリンクを有効にするにはカーネル側の依存を先に導入する必要があります。

```bash
corepack pnpm install:editor-web
corepack pnpm build:editor-web
```

フロントエンドの出力先は `packages/editor-web/dist` です。`kernel/` には一度ビルドした共有レンダラーをそのまま配置します。

テストは個別に実行します。ネイティブホストのプロトコルは `corepack pnpm test:editor-web`、共有カーネルの契約は `corepack pnpm test:editor-core` です。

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

### VS Code 拡張機能

VS Code ≥ 1.120 · [VSIX](../../apps/vscode/README.md)

```bash
corepack pnpm install:vscode
corepack pnpm package:vscode
```

## ライセンス

アプリケーションはMITライセンスの下で提供されています。詳細は [LICENSE](../../LICENSE) をご覧ください。

[fcz](https://github.com/zhuanshunjishi2017) & [NaBian](https://github.com/Na-Bian)
