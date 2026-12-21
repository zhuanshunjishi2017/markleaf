package com.markleaf.app.editor

import android.content.Context

/**
 * 文档主题样式资产（spec §4/§7）：applyStyles 载荷由 base.css（排版基础，
 * 定义 --ml-* 变量与文档排版）+ 颜色主题 css + 排版样式 css 组装。
 * 颜色主题目录运行时从 assets 解析（对齐桌面 StyleManager：id/@name/@mode
 * 取自 css 头部元数据注释，@mode 决定浅色/深色归类），排版样式目录为静态清单。
 */
object StyleAssets {

    const val BASE_CSS = "editor/styles/base.css"
    const val DEFAULT_TYPOGRAPHY_ID = "serif"

    /** 内置兜底主题（目录缺项/首选项存了已下线主题时使用；对齐桌面 StyleManager）。 */
    const val FALLBACK_LIGHT_THEME = "colors-default-light"
    const val FALLBACK_DARK_THEME = "colors-dark"

    /** 颜色主题（@name 为 css 元数据原文名，展示时经 L10n；isDark 来自 @mode）。 */
    data class ColorTheme(val id: String, val name: String, val isDark: Boolean, val preview: Map<String, Int> = emptyMap())

    private val previewColor = Regex("""--(bg-primary|bg-secondary|bg-selected|text-secondary|text-primary|theme-light|icon)\s*:\s*#([0-9A-Fa-f]{6})\s*;""")

    internal fun previewColors(css: String): Map<String, Int> = previewColor.findAll(css).associate {
        it.groupValues[1] to (it.groupValues[2].toInt(16) or 0xff000000.toInt())
    }

    /** 排版样式（id 对齐 styles 目录下同名排版 css 文件名）。
     *  第二项是显示名（简体原文，作 L10n 键），展示时经 L10n 翻译。 */
    val TYPOGRAPHY_STYLES: List<Pair<String, String>> = listOf(
        "serif" to "衬线（默认）",
        "sans" to "无衬线",
        "minimal" to "极简",
        "notebook" to "笔记本",
        "magazine" to "杂志",
        "latex" to "LaTeX",
        "retro-print" to "印刷品(铅字排印)",
    )

    /** 只作依赖、不列为可选项的排版样式：被别的样式 @depends（latex、
     *  retro-print 都依赖 print）。样式目录里必须带上它们，前端的
     *  resolveTypographyStyle 才能沿 dependsOn 回溯到。 */
    val DEPENDENCY_ONLY_STYLES: List<String> = listOf("print")

    /** 各排版样式的 @depends（与 packages/styles 下各 css 头部一致）。声明在
     *  CATALOG_STYLES 之前：object 按声明顺序初始化。 */
    private val STYLE_DEPENDENCIES: Map<String, String> = mapOf(
        "latex" to "print",
        "retro-print" to "print",
    )

    /** 样式目录载荷里的全部样式 id。前端把整个目录按数组顺序逐个注入 <style>，
     *  同特异度的规则后者覆盖前者，所以数组顺序就是层叠顺序：被依赖的样式
     *  必须排在依赖它的样式之前（与 macOS StyleManager.topologicalSort 同一规则）。
     *  否则 print.css 会反过来盖掉 latex / retro-print 的正文规则。
     *
     *  依赖关系写在各 css 头部的 @depends 里，是静态的，这里照抄一份用于排序；
     *  载荷里的 dependsOn 字段仍由 parseStyleDependency 从 css 实际解析。
     *  StyleAssetsBundledTest 核对两者一致。 */
    val CATALOG_STYLES: List<String> = topologicalSort(
        TYPOGRAPHY_STYLES.map { it.first } + DEPENDENCY_ONLY_STYLES,
    ) { id -> STYLE_DEPENDENCIES[id] }

    /** 依赖拓扑排序：被依赖者排前。依赖缺失或成环的样式按原顺序留在最后
     *  （与 macOS StyleManager.topologicalSort 同一算法）。 */
    fun topologicalSort(styleIds: List<String>, dependencyOf: (String) -> String?): List<String> {
        val sorted = mutableListOf<String>()
        var remaining = styleIds
        val added = mutableSetOf<String>()
        var changed = true
        while (remaining.isNotEmpty() && changed) {
            changed = false
            val kept = mutableListOf<String>()
            for (id in remaining) {
                val dependency = dependencyOf(id)
                if (dependency == null || added.contains(dependency)) {
                    sorted.add(id)
                    added.add(id)
                    changed = true
                } else {
                    kept.add(id)
                }
            }
            remaining = kept
        }
        sorted.addAll(remaining)
        return sorted
    }

    // Touch selection stays on the page palette even when imported desktop hover colors are neutral.
    val blockInteractionCss = """
        @supports (color: color-mix(in srgb, black, white)) {
            .ml-block-handle.ml-block-handle-overlay {
                background-color: color-mix(in srgb, var(--bg-primary) 90%, var(--text-primary));
                color: color-mix(in srgb, var(--text-primary) 80%, var(--bg-primary));
            }
            .ml-block-handle.ml-block-handle-active {
                background-color: color-mix(in srgb, var(--bg-primary) 78%, var(--text-primary));
                color: var(--text-primary);
            }
            .markleaf-document .markleaf-block-active {
                background-color: color-mix(in srgb, var(--bg-primary) 92%, var(--text-primary));
            }
        }
    """.trimIndent()

    fun readBaseCss(context: Context): String = read(context, BASE_CSS)

    fun readColorThemeCss(context: Context, themeId: String): String =
        userThemes(context)[themeId]?.css ?: read(context, "editor/styles/$themeId.css")

    fun readTypographyCss(context: Context, styleId: String): String =
        read(context, "editor/styles/$styleId.css")

    /** 样式 css 头部注释里的 `@depends:`（与桌面 StyleManager.parseMetadata 同一
     *  规则：只看首个注释块）。无依赖返回 null。 */
    fun parseStyleDependency(css: String): String? =
        Regex("@depends:\\s*([\\w-]+)").find(css.substringBefore("*/"))?.groupValues?.get(1)

    /** 颜色主题元数据解析：取 css 头部注释块里的 `@name:` 与 `@mode:`。 */
    fun parseThemeMeta(css: String): Pair<String, Boolean> {
        val header = css.substringBefore("*/")
        val name = Regex("@name:\\s*(.+)").find(header)?.groupValues?.get(1)?.trim().orEmpty()
        val isDark = Regex("@mode:\\s*(\\w+)").find(header)?.groupValues?.get(1) == "dark"
        return name to isDark
    }

    @Volatile
    private var cachedThemes: List<ColorTheme>? = null

    @Volatile
    private var imported: Map<String, UserThemes.Candidate>? = null

    @Synchronized
    private fun userThemes(context: Context): Map<String, UserThemes.Candidate> =
        imported ?: UserThemes.load(context).associateBy { it.theme.id }.also { imported = it }

    @Synchronized
    internal fun install(context: Context, candidate: UserThemes.Candidate) {
        UserThemes.save(context, candidate)
        imported = userThemes(context) + (candidate.theme.id to candidate)
    }

    fun colorThemes(context: Context): List<ColorTheme> {
        val users = userThemes(context)
        if (users.isEmpty()) return bundled(context)
        return bundled(context).filterNot { it.id in users } + users.values.map { it.theme }
    }

    private fun bundled(context: Context): List<ColorTheme> {
        cachedThemes?.let { return it }
        val themes = context.assets.list("editor/styles").orEmpty()
            .filter { it.startsWith("colors-") && it.endsWith(".css") }
            .sorted()
            .map { fileName ->
                val id = fileName.removeSuffix(".css")
                val css = read(context, "editor/styles/$fileName")
                val (name, isDark) = parseThemeMeta(css)
                ColorTheme(id, name.ifEmpty { id }, isDark, previewColors(css))
            }
        cachedThemes = themes
        return themes
    }

    /**
     * 解析生效主题：关闭「与操作系统同步」且已选主题在目录内 → 已选；
     * 否则按系统外观取默认浅/深主题，缺失时逐级回退到内置兜底
     * （对齐桌面 StyleManager.defaultThemeID 的回退链）。
     */
    fun resolveColorThemeId(
        selected: String,
        followSystem: Boolean,
        systemDark: Boolean,
        preferredLight: String,
        preferredDark: String,
        catalog: List<ColorTheme>,
    ): String {
        fun contains(id: String) = catalog.any { it.id == id }
        if (!followSystem && contains(selected)) return selected
        val preferred = if (systemDark) preferredDark else preferredLight
        val builtIn = if (systemDark) FALLBACK_DARK_THEME else FALLBACK_LIGHT_THEME
        val matching = catalog.filter { it.isDark == systemDark }
        return matching.firstOrNull { it.id == preferred }?.id
            ?: matching.firstOrNull { it.id == builtIn }?.id
            ?: matching.firstOrNull()?.id ?: catalog.firstOrNull()?.id ?: builtIn
    }

    private fun read(context: Context, path: String): String =
        context.assets.open(path).use { stream ->
            stream.readBytes().decodeToString()
        }
}
