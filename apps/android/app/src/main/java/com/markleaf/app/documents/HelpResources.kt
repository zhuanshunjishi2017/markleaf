package com.markleaf.app.documents

import android.content.Context

/** 「更多」菜单帮助文档的资产路径与语言回退（对齐桌面 SampleDocumentResource /
 *  ChangelogResource / WelcomeResource）。
 *
 *  资产统一在 `editor/help/` 下：只有示例由 sync-editor-assets 从桌面的源目录同步进来
 *  （与 macOS/Windows 共用同一份文件）；欢迎文档和更新内容是安卓专属的四种语言版本
 *  （src/main/assets）。更新内容不拷桌面的：桌面的条目写的是各自的窗口、菜单和
 *  快捷键，与安卓对不上，安卓从 1.7.9 首发起只记自己的变化（见 HelpResourcesTest）。 */
object HelpResources {

    /** 更新内容与欢迎文档支持的语言；其余显示语言回退到简体中文。 */
    private val supportedLanguages = setOf("zh-Hans", "zh-Hant", "en", "ja")
    private const val fallbackLanguage = "zh-Hans"

    private const val SAMPLES_DIR = "editor/help/samples"
    private const val CHANGELOG_DIR = "editor/help/changelog"
    private const val WELCOME_DIR = "editor/help/welcome"

    /** 内置示例文档；列表顺序就是菜单顺序（由浅入深），与桌面 allCases 一致。 */
    val sampleIds: List<String> = listOf(
        "markdown-basics",
        "lists-and-tasks",
        "tables",
        "images",
        "footnotes-and-links",
        "alert-examples",
        "code-blocks",
        "math-formulas",
        "mermaid-diagrams",
        "yaml-front-matter-basic",
        "yaml-front-matter-advanced",
        "TypographyProjectionDemo",
    )

    /** 请求语言优先，简体中文垫底；请求语言本身就是简体中文时只有一个候选。 */
    fun candidateFileNames(displayLanguage: String, build: (language: String) -> String): List<String> {
        val language = if (displayLanguage in supportedLanguages) displayLanguage else fallbackLanguage
        val requested = build(language)
        val fallback = build(fallbackLanguage)
        return if (requested == fallback) listOf(fallback) else listOf(requested, fallback)
    }

    /** 示例菜单标题（简体原文，作 L10n 键），与 macOS SampleDocumentResource.titleKey 同一组。 */
    private val sampleTitles = mapOf(
        "markdown-basics" to "Markdown 基础",
        "lists-and-tasks" to "列表与任务",
        "tables" to "表格",
        "images" to "图片",
        "footnotes-and-links" to "脚注与链接",
        "alert-examples" to "提示框",
        "code-blocks" to "代码块",
        "math-formulas" to "公式",
        "mermaid-diagrams" to "图表",
        "yaml-front-matter-basic" to "YAML 基础",
        "yaml-front-matter-advanced" to "YAML 进阶",
        "TypographyProjectionDemo" to "中文排版样张",
    )

    fun sampleTitleKey(sampleId: String): String = sampleTitles[sampleId] ?: sampleId

    fun readWelcome(context: Context, displayLanguage: String): String? =
        readFirstExisting(context, candidateFileNames(displayLanguage) { "$WELCOME_DIR/welcome.android.$it.md" })

    fun readChangelog(context: Context, displayLanguage: String): String? =
        readFirstExisting(context, candidateFileNames(displayLanguage) { "$CHANGELOG_DIR/changelog.$it.md" })

    fun readSample(context: Context, sampleId: String): String? {
        // 样例 id 来自固定清单；仍做一次白名单校验，避免将来改成动态来源后
        // 拼出带路径分隔符的资产名。
        if (sampleId !in sampleIds) return null
        return readAsset(context, "$SAMPLES_DIR/$sampleId.md")?.let(::adaptSampleForTouch)
    }

    /** 示例与桌面共用同一份文件，文中的「右键菜单」在安卓上是长按菜单。
     *  只替换这一个确切词组：桌面的措辞保持原样，安卓读出来贴合自己的交互，
     *  桌面以后新增的示例也自动适配。示例文档本身只有简体中文，不经 L10n。 */
    fun adaptSampleForTouch(markdown: String): String =
        markdown.replace("右键菜单", "长按菜单")

    private fun readFirstExisting(context: Context, paths: List<String>): String? =
        paths.asSequence().mapNotNull { readAsset(context, it) }.firstOrNull()

    private fun readAsset(context: Context, path: String): String? = try {
        context.assets.open(path).use { it.readBytes().decodeToString() }
    } catch (_: java.io.FileNotFoundException) {
        null
    } catch (_: Exception) {
        null
    }
}
