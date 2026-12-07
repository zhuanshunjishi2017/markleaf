package com.markleaf.app.fonts

import androidx.test.core.app.ApplicationProvider
import com.markleaf.app.editor.StyleAssets
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** @font-face 规则的生成：URL 必须指向拦截器能解析的 `/fonts/<packId>/<file>`。
 *
 *  这组用例针对一个真实缺陷：URL 里曾拼进了整个 Pack 对象的 toString()
 *  （`/fonts/Pack(id=computer-modern, …)/cmunrm.ttf`），字体请求全部 404，
 *  安装成功但字体从不生效。只测清单元数据发现不了，所以直接断言生成的文本。 */
class OptionalFontFacesTest {

    private val modern = OptionalFontCatalog.pack("computer-modern")!!
    private val wenkai = OptionalFontCatalog.pack("lxgw-wenkai")!!

    @Test
    fun urlUsesThePackIdAndTheFileName() {
        val roman = modern.files.first { it.fileName == "cmunrm.ttf" }
        val rules = fontFaceRules(listOf(modern to roman))
        // cmunrm 挂在三个族名上，各生成一条规则，src 都指向同一个文件
        val urls = Regex("""url\("([^"]+)"\)""").findAll(rules).map { it.groupValues[1] }.toList()
        assertEquals(
            List(3) { "https://assets.local/fonts/computer-modern/cmunrm.ttf" },
            urls,
        )
    }

    /** 清单里全部字体包的全部字体。 */
    private val everyFont = OptionalFontCatalog.packs.flatMap { pack -> pack.files.map { pack to it } }

    @Test
    fun noRuleLeaksThePackObjectIntoTheUrl() {
        val rules = fontFaceRules(everyFont)
        assertTrue("URL 里不应出现 Pack(...) 的对象描述", !rules.contains("Pack("))
        assertTrue(rules.isNotEmpty())
    }

    @Test
    fun everyUrlResolvesToAnInstalledFile() {
        val rules = fontFaceRules(everyFont)
        val urls = Regex("""url\("https://assets\.local(/fonts/[^"]+)"\)""").findAll(rules).map { it.groupValues[1] }.toList()
        assertTrue(urls.size > 10)
        for (path in urls) {
            // 拦截器按 `/fonts/<packId>/<file>` 解析：路径必须落在某个包的清单内
            val segments = path.removePrefix("/fonts/").split('/')
            assertEquals("$path 应为 /fonts/<packId>/<file>", 2, segments.size)
            val pack = OptionalFontCatalog.pack(segments[0])
            assertTrue("未知的包: ${segments[0]}", pack != null)
            assertTrue("不在清单内的文件: $path", requireNotNull(pack).files.any { it.fileName == segments[1] })
        }
    }

    @Test
    fun chineseFileNamesGoIntoTheUrlAsTheyAre() {
        // 汇文/朝华包的文件名是中文。WebView 发请求时会把它们转成百分号编码，
        // 拦截器拿到的 url.path 是解码后的，和清单里的文件名逐字相同
        val oldTypeface = OptionalFontCatalog.pack("old-typeface")!!
        val song = oldTypeface.files.first { it.fileName == "京華老宋体V3.0.TTF" }
        val rules = fontFaceRules(listOf(oldTypeface to song))
        assertEquals(
            "@font-face{font-family:\"KingHwaOldSong\";src:url(\"https://assets.local/fonts/old-typeface/京華老宋体V3.0.TTF\") " +
                "format(\"truetype\");font-weight:normal;font-style:normal;font-display:swap;}",
            rules,
        )
    }

    @Test
    fun descriptorsFollowTheCatalog() {
        val boldItalic = modern.files.first { it.fileName == "cmunbi.ttf" }
        val rules = fontFaceRules(listOf(modern to boldItalic))
        val first = rules.lineSequence().first()
        assertTrue(first, first.contains("""font-family:"CMU Serif";"""))
        assertTrue(first, first.contains("font-weight:bold;"))
        assertTrue(first, first.contains("font-style:italic;"))
        assertTrue(first, first.contains("""format("truetype");"""))
        assertTrue(first, first.contains("font-display:swap;"))
    }

    @Test
    fun fontsWithoutAFamilyProduceNoRule() {
        // CMU Sans / Bright / Concrete 等没有对应的 CSS 描述符：照样安装，但不生成 @font-face
        val sans = modern.files.first { it.fileName == "cmunss.ttf" }
        assertEquals("", fontFaceRules(listOf(modern to sans)))
        assertEquals("", fontFaceRules(emptyList()))
    }

    @Test
    fun requestPathIsPlainAndSlashSafe() {
        assertEquals("/fonts/lxgw-wenkai/LXGWWenKai-Regular.ttf", fontRequestPath("lxgw-wenkai", "LXGWWenKai-Regular.ttf"))
    }
}

/** 需要打包进 APK 的真实样式文件：字体包声明的族名必须是样式 css 里用到的。 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class OptionalFontFacesBundledTest {

    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()

    @Test
    fun fontFacesDeclareTheFamiliesTheirStyleUses() {
        // 每个字体包生成的 @font-face 族名，必须是所属样式 css 里声明的字体族名，
        // 否则字体装了也匹配不上。样式和清单任何一边改了，这里都会发现。
        val cases = mapOf(
            "computer-modern" to "latex.css",
            "lxgw-wenkai" to "notebook.css",
            "old-typeface" to "retro-print.css",
        )
        for ((packId, cssFile) in cases) {
            val css = StyleAssets.readTypographyCss(context, cssFile.removeSuffix(".css"))
            val declared = fontFamiliesDeclaredIn(css)
            val pack = OptionalFontCatalog.pack(packId)!!
            val faces = fontFaceRules(pack.files.map { pack to it })
            val families = Regex("""font-family:"([^"]+)";""").findAll(faces).map { it.groupValues[1] }.toSet()
            assertTrue("$packId 没有生成任何 @font-face", families.isNotEmpty())
            for (family in families) {
                assertTrue("$packId 声明的族名 \"$family\" 不在 $cssFile 的 font-family 里", family in declared)
            }
        }
    }

    @Test
    fun retroPrintRecoversEveryOptionalFamilyItAsksFor() {
        // 反过来查一遍：retro-print.css 引用的字体族里，除了系统字体（黑体、宋体、
        // 楷体、仿宋、Courier New 和通用族名这些回退）之外，每一个都得由汇文/朝华包
        // 接住，否则装了字体，这一路文字仍然悄悄退回系统字体
        val css = StyleAssets.readTypographyCss(context, "retro-print")
        val systemFallbacks = setOf("黑体", "宋体-简", "宋体", "楷体", "KaiTi", "仿宋", "FangSong", "Courier New", "serif", "sans-serif", "monospace")
        val pack = OptionalFontCatalog.pack("old-typeface")!!
        val provided = Regex("""font-family:"([^"]+)";""").findAll(fontFaceRules(pack.files.map { pack to it }))
            .map { it.groupValues[1] }.toSet()
        assertEquals(
            fontFamiliesDeclaredIn(css) - systemFallbacks,
            provided,
        )
        // 7 个字体全部挂上了族名
        assertEquals(pack.files.size, pack.files.count { it.families.isNotEmpty() })
    }

    private fun fontFamiliesDeclaredIn(css: String): Set<String> = Regex("""font-family:\s*([^;]+);""").findAll(css)
        .flatMap { match -> match.groupValues[1].split(',') }
        .map { it.trim().trim('"').removeSuffix("!important").trim() }
        .toSet()
}
