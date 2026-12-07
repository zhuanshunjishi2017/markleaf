package com.markleaf.app.documents

import androidx.test.core.app.ApplicationProvider
import com.markleaf.app.L10n
import com.markleaf.app.editor.StyleAssets
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** 「更多」菜单帮助文档：资产随 APK 打包齐全、按显示语言读取并回退。 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class HelpResourcesTest {

    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()

    @Test
    fun sampleIdsMatchTheDesktopMenuOrder() {
        // 与 macOS SampleDocumentResource.allCases 同序、同文件名
        assertEquals(
            listOf(
                "markdown-basics", "lists-and-tasks", "tables", "images", "footnotes-and-links",
                "alert-examples", "code-blocks", "math-formulas", "mermaid-diagrams",
                "yaml-front-matter-basic", "yaml-front-matter-advanced", "TypographyProjectionDemo",
            ),
            HelpResources.sampleIds,
        )
    }

    @Test
    fun everySampleIsBundled() {
        HelpResources.sampleIds.forEach { id ->
            val markdown = HelpResources.readSample(context, id)
            assertNotNull("sample not bundled: $id", markdown)
            assertTrue("sample is empty: $id", markdown!!.trim().isNotEmpty())
        }
    }

    @Test
    fun welcomeIsBundledInAllFourLanguages() {
        listOf("zh-Hans", "zh-Hant", "en", "ja").forEach { language ->
            val markdown = HelpResources.readWelcome(context, language)
            assertNotNull("welcome missing: $language", markdown)
            assertTrue(markdown!!.startsWith("# "))
        }
    }

    @Test
    fun changelogIsBundledInAllFourLanguages() {
        listOf("zh-Hans", "zh-Hant", "en", "ja").forEach { language ->
            val markdown = HelpResources.readChangelog(context, language)
            assertNotNull("changelog missing: $language", markdown)
            assertTrue(markdown!!.startsWith("# "))
        }
    }

    @Test
    fun unsupportedLanguageFallsBackToSimplifiedChinese() {
        val fallback = HelpResources.readWelcome(context, "fr")
        assertEquals(HelpResources.readWelcome(context, "zh-Hans"), fallback)
        assertEquals(HelpResources.readChangelog(context, "ko"), HelpResources.readChangelog(context, "zh-Hans"))
    }

    @Test
    fun eachLanguageGetsItsOwnDocument() {
        val zhHans = HelpResources.readWelcome(context, "zh-Hans")!!
        val zhHant = HelpResources.readWelcome(context, "zh-Hant")!!
        val en = HelpResources.readWelcome(context, "en")!!
        val ja = HelpResources.readWelcome(context, "ja")!!
        assertEquals(4, setOf(zhHans, zhHant, en, ja).size)
        // 繁体欢迎文档用的是繁体用词，而不是简体原文
        assertTrue(zhHant.contains("歡迎"))
        assertTrue(en.contains("Welcome"))
        assertTrue(ja.contains("ようこそ"))
    }

    @Test
    fun candidateFileNamesPreferTheRequestedLanguageThenFallBack() {
        val build: (String) -> String = { "changelog.$it.md" }
        assertEquals(listOf("changelog.ja.md", "changelog.zh-Hans.md"), HelpResources.candidateFileNames("ja", build))
        assertEquals(listOf("changelog.en.md", "changelog.zh-Hans.md"), HelpResources.candidateFileNames("en", build))
        // 简体中文是垫底语言：请求它时只有一个候选，不重复
        assertEquals(listOf("changelog.zh-Hans.md"), HelpResources.candidateFileNames("zh-Hans", build))
        // 不支持的语言直接落到简体
        assertEquals(listOf("changelog.zh-Hans.md"), HelpResources.candidateFileNames("fr", build))
    }

    @Test
    fun androidWelcomeNamesMenusAndTouchActionsInsteadOfDesktopShortcuts() {
        // 桌面欢迎文档写的是 Command+N 之类的 macOS 快捷键和窗口底部按钮，安卓上不存在
        listOf("zh-Hans", "zh-Hant", "en", "ja").forEach { language ->
            val markdown = HelpResources.readWelcome(context, language)!!
            assertFalse("$language mentions a Command shortcut", markdown.contains("Command"))
            assertFalse("$language mentions a Ctrl shortcut", markdown.contains("Ctrl"))
        }
        val zhHans = HelpResources.readWelcome(context, "zh-Hans")!!
        assertTrue(zhHans.contains("☰"))
        assertTrue(zhHans.contains("源码/可视化"))
    }

    @Test
    fun androidWelcomeMatchesBeingOpenedReadOnly() {
        // 欢迎文档以只读方式打开，与桌面一致（macOS openWelcome、Windows ShowWelcomeAsync 同为只读）。
        // 开头要先交代只读、再告诉读者怎么关闭：正文里的动手练习和结尾的「继续修改它」才讲得通。
        // 也不能再把自己称作「可编辑文档」——可编辑的练习文档是示例文档。
        val expectations = mapOf(
            "zh-Hans" to WelcomeWording("以只读方式打开", "在「视图」菜单里关掉「只读模式」", "可编辑文档"),
            "zh-Hant" to WelcomeWording("以唯讀方式開啟", "在「檢視」選單裡關閉「唯讀模式」", "可編輯文件"),
            "en" to WelcomeWording("opens read-only", "turn off Read-Only Mode in the View menu", "editable introduction"),
            "ja" to WelcomeWording("読み取り専用で開かれ", "「表示」メニューの「読み取り専用」をオフ", "編集可能"),
        )
        expectations.forEach { (language, expected) ->
            val markdown = HelpResources.readWelcome(context, language)!!
            val opening = markdown.lineSequence().take(8).joinToString("\n")
            assertTrue("$language welcome does not say it opens read-only", opening.contains(expected.opensReadOnly))
            assertTrue("$language welcome does not say how to turn off read-only mode", opening.contains(expected.howToUnlock))
            assertFalse("$language welcome calls itself editable: ${expected.editableClaim}", markdown.contains(expected.editableClaim))
        }
    }

    @Test
    fun androidWelcomeNamesMenusTheWayTheInterfaceDoes() {
        // 文中「…」里引用的都是界面上的名称：菜单、菜单项、状态栏开关。写错一个读者就找不到那个菜单——
        // 繁体的「视图」叫「檢視」而不是「顯示方式」，英文的「查找与替换」叫 Find & Replace，日文的「新建」叫「新規作成」。
        // 简体以原文为键；其余语言既认原文（未收录时回退显示原文），也认本语言的译文。
        val uiNames = { language: String ->
            L10n.keysOf("zh-Hant").flatMapTo(mutableSetOf()) { listOf(it, L10n.translate(it, language)) }
        }
        mapOf("zh-Hans" to L10n.keysOf("zh-Hant"), "zh-Hant" to uiNames("zh-Hant"), "ja" to uiNames("ja")).forEach { (language, known) ->
            val markdown = HelpResources.readWelcome(context, language)!!
            Regex("「([^」]+)」").findAll(markdown).map { it.groupValues[1] }.forEach { name ->
                assertTrue("$language welcome cites a UI name that does not exist: $name", name in known)
            }
        }
        // 英文不带引号：点名「某某菜单」、菜单路径「›」和「选择某某」里的名称。
        val english = uiNames("en")
        val markdown = HelpResources.readWelcome(context, "en")!!
        val cited = Regex("""\bthe ([A-Z][A-Za-z&… ]{1,28}?) menu|› ([A-Z][A-Za-z&… ]{1,28}?)(?=[,|]|$)|[Cc]hoose ([A-Z][A-Za-z&… ]{1,28}?)(?= in| from|$)""")
            .findAll(markdown).flatMap { it.groupValues.drop(1) }.map { it.trim() }.filter { it.isNotEmpty() }.toSet()
        cited.forEach { name ->
            assertTrue("English welcome cites a UI name that does not exist: $name", name in english)
        }
    }

    // ── 更新内容：安卓专属，不拷桌面的 ──
    // 桌面的更新内容写的是各自的窗口、菜单栏和快捷键，与安卓对不上。安卓从 1.7.9
    // 首发起只记自己的变化，四种语言是同一份内容的四种写法。

    private val changelogLanguages = listOf("zh-Hans", "zh-Hant", "en", "ja")

    /** 各语言的文档标题。 */
    private val changelogTitles = mapOf(
        "zh-Hans" to "# MarkLeaf 更新内容",
        "zh-Hant" to "# MarkLeaf 更新內容",
        "en" to "# MarkLeaf Changelog",
        "ja" to "# MarkLeaf 更新履歴",
    )

    /** 各语言的小节标题，按出现顺序；一个版本可以缺某一节，但顺序不能乱。 */
    private val changelogSections = mapOf(
        "zh-Hans" to listOf("新增", "更改", "修复"),
        "zh-Hant" to listOf("新增", "變更", "修復"),
        "en" to listOf("New", "Changed", "Fixed"),
        "ja" to listOf("追加", "変更", "修正"),
    )

    /** 最早一个版本里交代「这是安卓首发」的那句话。 */
    private val changelogDebut = mapOf(
        "zh-Hans" to "MarkLeaf 安卓版首次发布",
        "zh-Hant" to "MarkLeaf Android 版首次發布",
        "en" to "First release of MarkLeaf for Android",
        "ja" to "MarkLeaf の Android 版を初めて公開",
    )

    /** 界面里已经不存在的旧名称 → 现在的名称。改名要向老用户交代，所以更新内容里
     *  允许出现旧名称，但只能出现在交代改名的那一条里：同一条里必须写上它现在叫什么。 */
    private val changelogFormerNames = mapOf(
        "zh-Hans" to mapOf("西文两端对齐" to "自适应两端对齐"),
        "zh-Hant" to mapOf("西文兩端對齊" to "自適應左右對齊"),
        "en" to mapOf("Justify Latin Text" to "Adaptive Justification"),
        "ja" to mapOf("西文両端揃え" to "適応的な両端揃え"),
    )

    /** 文档的结构：版本标题 → [(小节标题, 条目数)]，都按出现顺序。 */
    private fun changelogOutline(markdown: String): List<Pair<String, List<Pair<String, Int>>>> =
        markdown.split(Regex("(?m)^## ")).drop(1).map { versionBlock ->
            versionBlock.lineSequence().first().trim() to
                versionBlock.split(Regex("(?m)^### ")).drop(1).map { sectionBlock ->
                    val lines = sectionBlock.lines()
                    lines.first().trim() to lines.count { it.startsWith("- ") }
                }
        }

    /** 版本标题去掉日期后的数值，如 `1.7.10 — 2026-12-07` → [1, 7, 10]。 */
    private fun changelogVersionNumber(heading: String): List<Int> =
        heading.substringBefore(" — ").split('.').map(String::toInt)

    /** 逐段比较版本号；段数不同的，短的那边后面按 0 补齐（1.7 < 1.7.1）。 */
    private fun changelogVersionIsGreater(newer: List<Int>, older: List<Int>): Boolean {
        val size = maxOf(newer.size, older.size)
        for (index in 0 until size) {
            val left = newer.getOrElse(index) { 0 }
            val right = older.getOrElse(index) { 0 }
            if (left != right) return left > right
        }
        return false
    }

    @Test
    fun androidChangelogStartsFromTheFirstAndroidRelease() {
        changelogLanguages.forEach { language ->
            val markdown = HelpResources.readChangelog(context, language)!!
            assertEquals("$language changelog title", changelogTitles.getValue(language), markdown.lineSequence().first())
            val outline = changelogOutline(markdown)
            val headings = outline.map { it.first }
            // 安卓从 1.7.9 首发开始：桌面的 1.7.8.5、1.7.5… 不是安卓的版本
            assertEquals("oldest Android release: $language", "1.7.9", headings.last().substringBefore(" — "))
            assertEquals("versions are unique: $language", headings.size, headings.toSet().size)
            // 新的排在前面
            headings.zipWithNext().forEach { (newer, older) ->
                assertTrue(
                    "newest first, but $newer precedes $older ($language)",
                    changelogVersionIsGreater(changelogVersionNumber(newer), changelogVersionNumber(older)),
                )
            }
            headings.forEach { heading ->
                assertTrue("malformed version heading: $heading", Regex("\\d+(?:\\.\\d+){2,3} — \\d{4}-\\d{2}-\\d{2}").matches(heading))
            }
            // 首发那一版要交代这是安卓的第一次发布
            assertTrue("$language debut entry is missing", markdown.contains(changelogDebut.getValue(language)))
        }
    }

    @Test
    fun androidChangelogKeepsItsFourLanguagesInStep() {
        // 版本、每个版本的条目数都要一致，免得某种语言漏掉一个版本或一条修复
        val outlines = changelogLanguages.associateWith { changelogOutline(HelpResources.readChangelog(context, it)!!) }
        val reference = outlines.getValue("zh-Hans")
        outlines.forEach { (language, outline) ->
            assertEquals("$language changelog has different versions", reference.map { it.first }, outline.map { it.first })
            reference.zip(outline).forEach { (expected, actual) ->
                assertEquals("$language ${actual.first} has a different number of entries", expected.second.map { it.second }, actual.second.map { it.second })
                val sectionNames = actual.second.map { it.first }
                val allowed = changelogSections.getValue(language)
                // 小节标题是这个语言的，并且按 新增 → 更改 → 修复 的顺序
                assertTrue("$language uses an unexpected section: $sectionNames", sectionNames.all { it in allowed })
                assertEquals("$language sections out of order: $sectionNames", sectionNames, allowed.filter { it in sectionNames })
            }
        }
        // 四种语言各写各的，不是同一份文字换了个文件名
        assertEquals(4, changelogLanguages.map { HelpResources.readChangelog(context, it)!! }.toSet().size)
    }

    @Test
    fun androidChangelogHasNoDesktopOnlyContent() {
        // 一旦有人图省事把桌面的条目抄过来，这里的词就会冒出来
        val common: List<Any> = listOf("Command", Regex("\\bCmd\\b"), "Finder", "QuickLook", "Touch Bar")
        val desktopOnly = mapOf(
            "zh-Hans" to listOf<Any>("访达", "标签页", "菜单栏", "触控板", "右键", "窗口", "Dock"),
            "zh-Hant" to listOf<Any>("訪達", "索引標籤", "選單列", "觸控板", "右鍵", "視窗", "Dock"),
            "en" to listOf<Any>(Regex("\\btabs?\\b"), Regex("\\bwindow"), "right-click", Regex("Ctrl\\+click"), Regex("\\bDock\\b")),
            "ja" to listOf<Any>("ウインドウ", "ウィンドウ", "右クリック", Regex("タブ(?!レット)"), Regex("\\bDock\\b")),
        )
        changelogLanguages.forEach { language ->
            val markdown = HelpResources.readChangelog(context, language)!!
            (common + desktopOnly.getValue(language)).forEach { forbidden ->
                val found = if (forbidden is Regex) forbidden.containsMatchIn(markdown) else markdown.contains(forbidden as String)
                assertFalse("$language changelog mentions desktop-only content: $forbidden", found)
            }
        }
    }

    @Test
    fun androidChangelogCitesOnlyNamesFromTheAndroidInterface() {
        // 文中引用的界面名称都是安卓自己的叫法，写错一个读者就找不到那个菜单。
        // 简体以原文为键；其余语言既认原文（未收录时回退显示原文），也认本语言的译文。
        // 排版样式的名称不在 L10n 表里，而在 StyleAssets.TYPOGRAPHY_STYLES（首选项按 L10n.t 显示）。
        changelogLanguages.forEach { language ->
            val keys = L10n.keysOf("zh-Hant")
            val former = changelogFormerNames.getValue(language)
            val known = keys + keys.map { L10n.translate(it, language) } +
                StyleAssets.TYPOGRAPHY_STYLES.map { L10n.translate(it.second, language) } + former.keys
            val markdown = HelpResources.readChangelog(context, language)!!
            // 中日文用「…」，英文用弯引号
            val quoted = if (language == "en") Regex("“([^”]+)”") else Regex("「([^」]+)」")
            val cited = quoted.findAll(markdown).map { it.groupValues[1] }.toList()
            assertTrue("$language changelog cites no UI names at all", cited.isNotEmpty())
            cited.forEach { name ->
                assertTrue("$language changelog cites a UI name that does not exist: $name", name in known)
            }
            // 旧名称只在交代改名时放行：出现它的那一条里要同时写上现在的新名称
            markdown.lineSequence().filter { line -> former.keys.any { line.contains(it) } }.forEach { line ->
                former.filterKeys { it in line }.forEach { (old, new) ->
                    assertTrue("$language cites the former name $old without saying it is now $new", line.contains(new))
                }
            }
        }
    }

    private data class WelcomeWording(val opensReadOnly: String, val howToUnlock: String, val editableClaim: String)

    @Test
    fun readSampleRejectsIdsOutsideTheCatalog() {
        // 样例 id 是固定清单；清单外的一律读不到（也就拼不出越界的资产路径）
        assertNull(HelpResources.readSample(context, "../../Changelog/changelog.zh-Hans"))
        assertNull(HelpResources.readSample(context, "../welcome/welcome.android.zh-Hans"))
        assertNull(HelpResources.readSample(context, "not-a-sample"))
    }

    @Test
    fun samplesSayLongPressInsteadOfRightClick() {
        // 示例与桌面共用文件，文中的「右键菜单」在安卓上由长按触发
        // （WebView 的 contextmenu 事件）。每篇示例读出来都不该再提右键。
        HelpResources.sampleIds.forEach { id ->
            val markdown = HelpResources.readSample(context, id)!!
            assertFalse("$id still mentions 右键菜单", markdown.contains("右键菜单"))
        }
        val math = HelpResources.readSample(context, "math-formulas")!!
        assertTrue(math.contains("长按菜单选择「公式编号…」"))
    }

    @Test
    fun adaptSampleForTouchReplacesOnlyTheExactPhrase() {
        assertEquals("从长按菜单选择", HelpResources.adaptSampleForTouch("从右键菜单选择"))
        // 只动这一个确切词组：单独出现的「右键」不替换，避免误伤别的措辞
        assertEquals("右键单击此处", HelpResources.adaptSampleForTouch("右键单击此处"))
        assertEquals("没有相关词", HelpResources.adaptSampleForTouch("没有相关词"))
    }
}
