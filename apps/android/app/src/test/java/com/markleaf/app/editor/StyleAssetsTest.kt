package com.markleaf.app.editor

import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** 主题目录元数据解析 + 生效主题回退链（对齐桌面 StyleManager.defaultThemeID）。 */
class StyleAssetsTest {

    private val catalog = listOf(
        StyleAssets.ColorTheme("colors-apple-blue", "浅色", isDark = false),
        StyleAssets.ColorTheme("colors-apple-dark", "深色", isDark = true),
        StyleAssets.ColorTheme("colors-default-light", "旧版浅色", isDark = false),
        StyleAssets.ColorTheme("colors-dark", "旧版深色", isDark = true),
        StyleAssets.ColorTheme("colors-morandi-cyan", "莫兰迪青", isDark = false),
    )

    private fun resolve(
        selected: String = "colors-morandi-cyan",
        followSystem: Boolean,
        systemDark: Boolean,
        preferredLight: String = "colors-apple-blue",
        preferredDark: String = "colors-apple-dark",
        themes: List<StyleAssets.ColorTheme> = catalog,
    ) = StyleAssets.resolveColorThemeId(selected, followSystem, systemDark, preferredLight, preferredDark, themes)

    @Test
    fun parsesNameAndModeFromHeaderComment() {
        val css = "/* @type: color-theme\n   @name: 深色\n   @mode: dark */\n\n:root { --bg: #000; }"
        val (name, isDark) = StyleAssets.parseThemeMeta(css)
        assertEquals("深色", name)
        assertTrue(isDark)

        val light = StyleAssets.parseThemeMeta("/* @name: 浅色\n   @mode: light */ :root{}")
        assertEquals("浅色", light.first)
        assertFalse(light.second)
    }

    @Test
    fun parseIgnoresBodyAfterHeader() {
        // 正文里出现 @mode 不应影响判定（只读头部注释块）
        val css = "/* @name: X\n @mode: light */\n/* @mode: dark */ :root{}"
        assertFalse(StyleAssets.parseThemeMeta(css).second)
    }

    @Test
    fun followSystemPicksPreferredLightOrDarkTheme() {
        assertEquals("colors-apple-blue", resolve(followSystem = true, systemDark = false))
        assertEquals("colors-apple-dark", resolve(followSystem = true, systemDark = true))
    }

    @Test
    fun defaultsAreIndependentAndMustMatchAppearance() {
        assertEquals("colors-morandi-cyan", resolve(followSystem = false, systemDark = false,
            preferredLight = "colors-default-light", preferredDark = "colors-dark"))
        assertEquals("colors-default-light", resolve(followSystem = true, systemDark = false,
            preferredLight = "colors-apple-dark"))
        assertEquals("colors-dark", resolve(followSystem = true, systemDark = true,
            preferredDark = "colors-apple-blue"))
    }

    @Test
    fun followSystemIgnoresExplicitSelection() {
        assertEquals(
            "colors-apple-dark",
            resolve(selected = "colors-morandi-cyan", followSystem = true, systemDark = true),
        )
    }

    @Test
    fun explicitThemeIsPreservedAcrossSystemModeChanges() {
        assertEquals("colors-morandi-cyan", resolve(followSystem = false, systemDark = true))
        assertEquals(
            "colors-apple-dark",
            resolve(selected = "colors-apple-dark", followSystem = false, systemDark = false),
        )
    }

    @Test
    fun missingPreferredFallsBackToBuiltInThenCatalog() {
        // 首选项存了已下线主题 → 内置兜底
        assertEquals(
            "colors-dark",
            resolve(followSystem = true, systemDark = true, preferredDark = "colors-removed"),
        )
        assertEquals(
            "colors-default-light",
            resolve(followSystem = true, systemDark = false, preferredLight = "colors-removed"),
        )
        // 关闭同步但已选主题不在目录 → 同样走默认浅/深链路
        assertEquals(
            "colors-apple-blue",
            resolve(selected = "colors-removed", followSystem = false, systemDark = false),
        )
        // 目录里连内置兜底都没有 → 深色取首个深色主题
        val tiny = listOf(
            StyleAssets.ColorTheme("colors-a", "A", isDark = false),
            StyleAssets.ColorTheme("colors-b", "B", isDark = true),
        )
        assertEquals("colors-b", resolve(followSystem = true, systemDark = true, themes = tiny))
        assertEquals("colors-a", resolve(followSystem = true, systemDark = false, themes = tiny))
    }

    // ---- 排版样式的 @depends 解析（latex / retro-print 依赖 print） ----

    @Test
    fun parsesDependsFromTheHeaderComment() {
        assertEquals("print", StyleAssets.parseStyleDependency("/* @type: typography\n   @name: LaTeX\n   @depends: print */\n.x{}"))
        assertNull(StyleAssets.parseStyleDependency("/* @name: 衬线 */ .x{}"))
        // 只读首个注释块：正文里出现的 @depends 不算
        assertNull(StyleAssets.parseStyleDependency("/* @name: X */\n/* @depends: print */"))
    }

    @Test
    fun selectableStylesListLatexAndRetroPrintButNotPrintItself() {
        val ids = StyleAssets.TYPOGRAPHY_STYLES.map { it.first }
        assertEquals(listOf("serif", "sans", "minimal", "notebook", "magazine", "latex", "retro-print"), ids)
        assertEquals(listOf("print"), StyleAssets.DEPENDENCY_ONLY_STYLES)
        // 目录 = 可选项 + 纯依赖项，但按依赖拓扑排序：print 被 latex / retro-print
        // 依赖，必须排在它们之前
        assertEquals(ids, StyleAssets.CATALOG_STYLES.filter { it != "print" })
    }

    @Test
    fun dependenciesAreInjectedBeforeTheStylesThatDependOnThem() {
        // 前端把整个目录按数组顺序逐个注入 <style>，同特异度的规则后者覆盖前者。
        // print.css 与 latex.css 的正文规则特异度相同（.markleaf-style-X
        // .markleaf-document > p），print 若排在后面就会盖掉 latex 的正文字体——
        // 这是安卓上 LaTeX 样式曾经「看着像、其实没生效」的原因。
        val order = StyleAssets.CATALOG_STYLES
        val print = order.indexOf("print")
        assertTrue("print must be in the catalog", print >= 0)
        assertTrue("latex must come after print", order.indexOf("latex") > print)
        assertTrue("retro-print must come after print", order.indexOf("retro-print") > print)
    }

    @Test
    fun topologicalSortKeepsOriginalOrderOtherwise() {
        // 无依赖：原样
        assertEquals(listOf("a", "b", "c"), StyleAssets.topologicalSort(listOf("a", "b", "c")) { null })
        // 与 macOS 同一算法：一轮扫描里，依赖未满足的推到下一轮，其余先出。
        // 所以 [x, y, z, base]（x 依赖 base）出的是 y, z, base, x——只保证
        // 「被依赖者在前」，不保证依赖者的相对位置不变
        assertEquals(
            listOf("y", "z", "base", "x"),
            StyleAssets.topologicalSort(listOf("x", "y", "z", "base")) { id -> if (id == "x") "base" else null },
        )
        // 链式：c → b → a，逐轮回溯
        assertEquals(
            listOf("a", "b", "c"),
            StyleAssets.topologicalSort(listOf("c", "b", "a")) { id -> mapOf("c" to "b", "b" to "a")[id] },
        )
        // 被依赖者在列表里本来就靠前：顺序不变
        assertEquals(
            listOf("print", "serif", "latex"),
            StyleAssets.topologicalSort(listOf("print", "serif", "latex")) { id -> if (id == "latex") "print" else null },
        )
    }

    @Test
    fun topologicalSortLeavesCyclesAndMissingDependenciesAtTheEnd() {
        // 成环：谁也排不进去，按原顺序留在最后，不死循环
        assertEquals(
            listOf("solo", "p", "q"),
            StyleAssets.topologicalSort(listOf("p", "q", "solo")) { id -> if (id == "p") "q" else if (id == "q") "p" else null },
        )
        // 依赖了不在列表里的样式：当作排不进，留在最后
        assertEquals(listOf("solo", "x"), StyleAssets.topologicalSort(listOf("x", "solo")) { id -> if (id == "x") "ghost" else null })
    }

    @Test
    fun everyStyleIdMapsToExactlyOneTypographyEntry() {
        val ids = StyleAssets.CATALOG_STYLES
        assertEquals(ids.size, ids.toSet().size)
        StyleAssets.TYPOGRAPHY_STYLES.forEach { (id, _) -> assertTrue("orphan style $id", id in ids) }
    }
}

/** 需要真实资产的部分：合并后的 APK assets 里样式齐全，且依赖链能走通。 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StyleAssetsBundledTest {

    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()

    @Test
    fun everyBundledThemeProvidesPreviewColors() {
        val themes = StyleAssets.colorThemes(context)
        assertTrue(themes.any { it.isDark } && themes.any { !it.isDark })
        themes.forEach { theme ->
            assertTrue(theme.id, theme.preview.keys.containsAll(listOf("bg-primary", "bg-secondary", "text-primary")))
            assertTrue(theme.id, theme.preview["bg-primary"] != theme.preview["text-primary"])
        }
    }

    @Test
    fun everyCatalogStyleIsBundledAsACssFile() {
        StyleAssets.CATALOG_STYLES.forEach { id ->
            val css = runCatching { StyleAssets.readTypographyCss(context, id) }.getOrNull()
            assertNotNull("style css not bundled: $id", css)
            // serif 是「全部继承 base.css」的空排版样式，只有头部注释；其余样式有自己的规则
            assertTrue("style css is empty: $id", css!!.trim().isNotEmpty())
            assertTrue("style css has no header comment: $id", css.contains("@type: typography"))
        }
    }

    @Test
    fun bundledStylesDeclareTheirRealDependencies() {
        // 这两个样式继承 print 的版式；dependsOn 必须如实取自 css 头部，
        // 写死 "base" 会让前端的 resolveTypographyStyle 回溯不到 print
        assertEquals("print", StyleAssets.parseStyleDependency(StyleAssets.readTypographyCss(context, "latex")))
        assertEquals("print", StyleAssets.parseStyleDependency(StyleAssets.readTypographyCss(context, "retro-print")))
        listOf("serif", "sans", "minimal", "notebook", "magazine", "print").forEach { id ->
            assertNull("$id should have no @depends", StyleAssets.parseStyleDependency(StyleAssets.readTypographyCss(context, id)))
        }
    }

    @Test
    fun catalogOrderAgreesWithWhatTheBundledCssDeclares() {
        // 目录的顺序由 StyleAssets 里抄写的依赖表决定；这里用打包进来的 css 头部
        // 实际声明的 @depends 重新核对一遍，两处不一致就说明有人改了样式却没同步
        for (id in StyleAssets.CATALOG_STYLES) {
            val declared = StyleAssets.parseStyleDependency(StyleAssets.readTypographyCss(context, id)) ?: continue
            val position = StyleAssets.CATALOG_STYLES.indexOf(id)
            assertTrue(
                "$id depends on $declared, which must be injected before it",
                StyleAssets.CATALOG_STYLES.indexOf(declared) in 0 until position,
            )
        }
    }

    @Test
    fun dependencyChainResolvesToPrintBeforeTheStyleItself() {
        // 复刻前端 resolveTypographyStyle（editor-core/src/typography.ts）：先回溯依赖、
        // 再加入自身，被依赖的样式排在前面
        val order = mutableListOf<String>()
        val visited = mutableSetOf<String>()
        fun resolve(id: String) {
            if (!visited.add(id)) return
            StyleAssets.parseStyleDependency(StyleAssets.readTypographyCss(context, id))?.let { resolve(it) }
            order.add(id)
        }
        resolve("latex")
        assertEquals(listOf("print", "latex"), order)
        order.clear(); visited.clear(); resolve("retro-print")
        assertEquals(listOf("print", "retro-print"), order)
        order.clear(); visited.clear(); resolve("serif")
        assertEquals(listOf("serif"), order)
    }
}
