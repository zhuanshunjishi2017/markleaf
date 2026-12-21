package com.markleaf.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** 三张翻译表的键集合必须一致，且新加的界面字符串三种语言都有译文：
 *  缺译会让繁体/英文/日文用户在界面上看到简体中文。 */
class L10nParityTest {

    private val languages = listOf("zh-Hant", "en", "ja")

    @Test
    fun everyLanguageHasATable() {
        assertEquals(languages, L10n.translatedLanguages)
        languages.forEach { language -> assertTrue("$language has no entries", L10n.keysOf(language).size > 400) }
    }

    @Test
    fun allThreeTablesHaveTheSameKeys() {
        val reference = L10n.keysOf("zh-Hant")
        listOf("en", "ja").forEach { language ->
            val keys = L10n.keysOf(language)
            val missing = reference - keys
            val extra = keys - reference
            assertTrue("$language is missing: $missing", missing.isEmpty())
            assertTrue("$language has extra: $extra", extra.isEmpty())
        }
    }

    @Test
    fun noTableDefinesAKeyTwice() {
        // mapOf 取后者：重复键意味着前一条译文是死代码，改它不会有任何效果
        languages.forEach { language ->
            assertEquals("duplicate keys in $language", emptySet<String>(), L10n.duplicateKeys(language))
        }
    }

    @Test
    fun formatPlaceholdersSurviveTranslation() {
        // 译文里的占位符必须与原文一致，否则 String.format 会抛异常或串位
        languages.forEach { language ->
            L10n.language = language
            listOf(
                "当前版本 %s（构建 %s）" to listOf("1.7.10", "1005"),
                "发现新版本 %s" to listOf("1.8.0"),
                "已跳过版本 %s" to listOf("1.8.0"),
                "版本 %s（构建 %s）" to listOf("1.7.10", "1005"),
                "正在下载 %s（%s/%s）…" to listOf("X", "1", "2"),
                "正在校验并安装 %s（%s/%s）…" to listOf("X", "1", "2"),
                "字体下载失败（HTTP %s）。" to listOf("404"),
                "将移除 MarkLeaf 管理的“%s”字体文件。" to listOf("X"),
                "当前排版“%s”缺少字体包：%s。" to listOf("A", "B"),
                "当前排版缺少 %s 个字体包。" to listOf("1"),
            ).forEach { (format, args) ->
                val output = L10n.f(format, *args.toTypedArray())
                args.forEach { arg -> assertTrue("$language / $format lost 「$arg」 in: $output", output.contains(arg)) }
            }
        }
    }

    @Test
    fun newMenuStringsAreTranslatedInEveryLanguage() {
        val keys = listOf(
            "欢迎", "更新内容", "示例文档", "学习 Markdown…", "在线帮助", "管理可选字体…",
            "检查更新…", "Markdown 基础", "列表与任务", "脚注与链接", "图表", "YAML 基础", "YAML 进阶", "中文排版样张",
            "放弃未保存的修改？", "打开其他文档会替换当前文档，未保存的修改将丢失。",
            "当前已是最新版本", "下载更新", "跳过此版本", "稍后", "前往 GitHub Releases", "自动检查更新", "好", "重试",
            "所用排版样式", "字体包", "管理可选字体", "安装", "已安装", "卸载字体？", "安装全部未安装字体", "查看许可证", "印刷品(铅字排印)", "项目主页", "GitHub 仓库",
            "安装包校验失败，未安装。", "更新",
        )
        // 「有译文」= 该语言的表里有这个键。不能用「译文 ≠ 原文」来判断：
        // 「表格」「清除」繁简同形，「前往 GitHub Releases」「LaTeX」各语言都保留原名。
        languages.forEach { language ->
            val table = L10n.keysOf(language)
            keys.forEach { key -> assertTrue("$language has no entry for 「$key」", key in table) }
        }
    }

    @Test
    fun previouslyMissingHistoryAndModeStringsAreNowTranslated() {
        // 这几条此前只有部分语言有译文（英文/日文用户会看到简体中文）
        languages.forEach { language ->
            val table = L10n.keysOf(language)
            listOf("确定要清除历史记录吗？", "此操作会删除最近的文件和文件夹记录。", "清除", "历史记录已清除", "源码/可视化")
                .forEach { key -> assertTrue("$language lacks 「$key」", key in table) }
        }
    }

    @Test
    fun simplifiedChineseReturnsTheSourceText() {
        assertEquals("欢迎", L10n.translate("欢迎", "zh-Hans"))
        assertEquals("发现新版本 %s", L10n.translate("发现新版本 %s", "zh-Hans"))
        // 未收录的键回退原文，而不是消失
        assertEquals("不存在的键", L10n.translate("不存在的键", "en"))
    }

    @Test
    fun sampleMenuTitlesMatchTheDesktopTitleKeys() {
        // 与 macOS SampleDocumentResource.titleKey 同一组键、同一顺序
        val expected = listOf(
            "Markdown 基础", "列表与任务", "表格", "图片", "脚注与链接", "提示框",
            "代码块", "公式", "图表", "YAML 基础", "YAML 进阶", "中文排版样张",
        )
        assertEquals(
            expected,
            com.markleaf.app.documents.HelpResources.sampleIds.map(com.markleaf.app.documents.HelpResources::sampleTitleKey),
        )
        // 每个标题在三种语言里都有词条
        expected.forEach { title ->
            languages.forEach { language -> assertTrue("「$title」 has no entry in $language", title in L10n.keysOf(language)) }
        }
    }
}
