# MarkLeaf for Android

MarkLeaf 的 Android 宿主（第四端）：查看 + 轻编辑 + 导出的 Markdown 编辑器，
复用桌面端的 `editor-web` 渲染内核（ProseMirror 可视化编辑 + CodeMirror 源码模式）。

## 架构

- **Kotlin + Jetpack Compose 壳**：顶栏菜单、侧栏抽屉（工作区/大纲）、状态栏、首选项、导出对话框
- **单个 WebView**：装载 `packages/editor-web/dist`（与 macOS/Windows/VS Code 逐字节同源）；一次只显示一篇文档，打开即替换
- **EditorBridge**：`protocol.ts` JSON 消息协议的 Kotlin 实现（`window.postMessage` 注入 + `markleafHost` JS 接口回传）
- **SAF 文档源**：单文件 + 授权文件夹（`DocumentSource` 抽象，远程源预留接口）
- **导出**：HTML（前端 export-html 分包）+ PDF（专用 WebView 打印适配器分页、PdfRenderer 预览、SAF 保存同一份 PDF）；系统打印预览作为兼容回退。

设计文档：`docs/superpowers/specs/2026-10-27-android-host-design.md`
实现计划：`docs/superpowers/plans/2026-10-27-android-host.md`

## 构建顺序（先内核后壳）

```bash
# 1. 构建共享前端（仓库根目录）
corepack pnpm --dir packages/editor-core install --frozen-lockfile
corepack pnpm --dir packages/editor-web install --frozen-lockfile
corepack pnpm --dir packages/editor-core build:renderer
corepack pnpm --dir packages/editor-web build

# 2. 构建 Android（需要 JDK 17+ 与 Android SDK，见 local.properties / ANDROID_HOME）
cd apps/android
./gradlew assembleDebug          # 产物 app/build/outputs/apk/debug/app-debug.apk
./gradlew testDebugUnitTest      # JVM 单测（Robolectric）
```

`sync-editor-assets` Gradle 任务会把 `packages/editor-web/dist` 拷入 APK
`assets/editor/` 并生成 SHA-256 清单（`asset-manifest.json`）；dist 缺失时构建
失败并提示先跑第 1 步。同一个任务还把 `packages/styles` 的样式放到
`assets/editor/styles/`，并把桌面的示例文档（`apps/macos/Samples`）同步到
`assets/editor/help/samples/`，所以改这个目录也会触发 Android CI。

欢迎文档和更新内容不拷桌面的，是安卓专属的四种语言版本，在
`src/main/assets/editor/help/` 下（`welcome/`、`changelog/`）。更新内容只记安卓上的变化，
从 1.7.9 安卓首发写起；文中引用的菜单和功能名称要用安卓界面里的叫法。
`HelpResourcesTest` 会核对四语的版本和条目数一致、不含桌面专属内容、界面名称确实存在。

排版样式有依赖时（如 `latex`、`retro-print` 头部的 `@depends: print`），前端把整个目录
按数组顺序逐个注入 `<style>`，同特异度的规则后者覆盖前者，所以**被依赖的样式必须排在前面**。
`StyleAssets.CATALOG_STYLES` 用 `topologicalSort` 保证这一点，`STYLE_DEPENDENCIES` 抄了一份依赖关系；
新增带 `@depends` 的样式时要同步改那里，`StyleAssetsBundledTest` 会核对两处是否一致。

可选字体的字体包清单（包、摘要、许可证、字体文件和 PostScript 名称）和 macOS、Windows 共用一份
`packages/optional-fonts/catalog.json`，`OptionalFontCatalogGenerated.kt` 由它生成，不要手改；
改了清单就在仓库根目录运行 `pnpm gen:optional-fonts`（`pnpm check:optional-fonts` 只比对）。
归档读取、条目校验、字体名称读取的测试样本也是三端共用（`tests/fixtures/optional-fonts`），
由 `node tests/fixtures/optional-fonts/build.mjs` 生成。把 Release 上的三个字体包放在一个目录里，
再用环境变量 `MARKLEAF_FONTPACK_DIR` 指向它，`OptionalFontVectorsTest` 会额外用真实的包跑一遍。

## 环境要求

- JDK 17+（工具链验证过 21）
- Android SDK：platform 36 + build-tools 36（`sdkmanager "platforms;android-36" "build-tools;36.0.0" platform-tools`）
- `apps/android/local.properties`：`sdk.dir=<SDK 路径>`（或设 `ANDROID_HOME`）
- minSdk 26 / targetSdk 36

## 发布

- `./gradlew assembleRelease` 产出未签名的 release 包，位于 `app/build/outputs/apk/release/`
- 正式发布由 `.github/workflows/release-android.yml` 完成：release tag 触发，用仓库 Actions 机密中的发布密钥签名，产物以 `MarkLeaf-<版本>-android.apk` 附到 Release
- 签名机密：`ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_PASSWORD`，密钥别名固定为 `markleaf`
- `.github/workflows/android.yml` 在相关路径的 push 和 pull request 上构建调试 APK 并运行单测。调试 APK 只作为本次运行的测试产物保留。

## 已知限制（第一版）

- PDF 页眉/页脚沿用桌面端预设，支持标题、页码、页码/总页数和自定义内容
- 远程文档源（SMB/WebDAV）未实现（`DocumentSource` 接口已预留）
- 标签拖拽排序、外接键盘快捷键管理未实现
- 「代码格式化器」窗口在 Android 上不提供：代码块只能用 APK 内置的 Prettier 格式化（JS/TS/JSON/CSS/HTML/YAML/Markdown 等）；
  桌面支持的外部工具（black、clang-format、gofmt 等）需要本机可执行文件，Android 无法调用。其他语言的代码块没有格式化入口：
  选择工具条不列「格式化代码块」，「格式」菜单里为不可用
- 「安装可选字体」下载到应用私有目录，只在 MarkLeaf 的编辑器和导出预览里生效，不安装到系统；
  导出的 HTML 在应用外打开时会回退为系统字体。三个字体包都可以安装：汇文/朝华包里没有随附许可证文件，
  授权依据是作者在活字库（huozi.cool）上的「字体授权」页，安装窗口里的「查看许可证」指向那里；
  这个包的条目名是 GBK 编码，由 `FontPackArchive` 解码，不能换成 `java.util.zip.ZipFile`
- 「检查更新」只按版本号比较（安装包的 versionCode 在发布流程里未被可靠设置，不比对构建号）；
  安装前需在系统设置里允许本应用「安装未知应用」
- 帮助文档（欢迎 / 更新内容 / 示例文档）是内存文档，会替换当前文档；有未保存的修改时先确认，
  被替换的内容可在「文件 › 恢复未保存的文档…」找回。欢迎和更新内容只读打开，示例文档可编辑（与桌面帮助菜单一致）
