package com.markleaf.app.fonts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** 可选字体：清单与 macOS 一致、归档校验规则、PostScript 名称读取。 */
class OptionalFontCatalogTest {

    @get:Rule
    val temporaryFolder = TemporaryFolder()

    // ---- 清单与 macOS OptionalFontCatalog 的一致性 ----

    @Test
    fun packsMatchTheDesktopCatalog() {
        assertEquals(listOf("computer-modern", "lxgw-wenkai", "old-typeface"), OptionalFontCatalog.packs.map { it.id })
        assertEquals(listOf("latex", "notebook", "retro-print"), OptionalFontCatalog.packs.map { it.styleId })
        assertEquals("1.7.2", OptionalFontCatalog.releaseTag)
    }

    @Test
    fun checksumsAndFileCountsMatchTheDesktopCatalog() {
        val modern = OptionalFontCatalog.pack("computer-modern")!!
        val wenkai = OptionalFontCatalog.pack("lxgw-wenkai")!!
        val oldTypeface = OptionalFontCatalog.pack("old-typeface")!!
        assertEquals("0d98d62459a131271d3bcf8b0a3e7831b49f4487fdd1eeddfef471b97408dc0a", modern.sha256)
        assertEquals("3b596205423d838ccd0965bfa2c7e8b6ebcb9d9284e1809e234ad1d5f441adef", wenkai.sha256)
        assertEquals("9ba9685369fd22f199fc45987f30cc5a44da5b41c4facd002e66ef10e9d997ad", oldTypeface.sha256)
        // 29 个文件：与 macOS 目录逐个核对过（含 cmunbl、cmunui 等冷门字形）
        assertEquals(29, modern.files.size)
        assertEquals(6, wenkai.files.size)
        assertEquals(7, oldTypeface.files.size)
        assertEquals("MarkLeaf-fontpack-computer-modern.zip", modern.assetName)
        assertEquals("SIL Open Font License.txt", modern.licenseFileName)
        assertEquals("OFL.txt", wenkai.licenseFileName)
    }

    @Test
    fun postScriptNamesAreUniqueInsideAPack() {
        // 名称是安装时的核对依据：同包内重复会让「哪一个文件都算对」
        assertEquals(OptionalFontCatalog.packs.map { it.id }, OptionalFontCatalog.packs.filter { it.isInstallable }.map { it.id })
        OptionalFontCatalog.packs.forEach { pack ->
            val names = pack.files.map { it.postScriptName }
            assertEquals("duplicate PostScript name in ${pack.id}", names.size, names.toSet().size)
            val fileNames = pack.files.map { it.fileName }
            assertEquals("duplicate file name in ${pack.id}", fileNames.size, fileNames.toSet().size)
        }
    }

    @Test
    fun oldTypefacePackInstallsOnTheAuthorsTermsWithoutABundledLicenseFile() {
        // 1.7.2 的包里没有许可证文件，字体内部也没有许可证字段；条款依据是作者在
        // 活字库上的「字体授权」页。有许可证名、有出处就允许安装，不再要求随附文件
        val pack = OptionalFontCatalog.pack("old-typeface")!!
        assertTrue(pack.isInstallable)
        assertNull(pack.unavailableReason)
        assertNull(pack.licenseFileName)
        assertTrue(pack.licenseName.orEmpty().contains("huozi.cool"))
        assertEquals("https://huozi.cool/", pack.licenseUrl)
        assertEquals("MarkLeaf-fontpack-old-typeface.zip", pack.assetName)
    }

    @Test
    fun oldTypefaceManifestNamesEveryFileInTheReleasePack() {
        // 文件名就是安装后的文件名，也是归档里的条目名（条目是 GBK 编码，由
        // FontPackArchive 解码）。与 Windows 目录列出的 7 个文件相同
        val pack = OptionalFontCatalog.pack("old-typeface")!!
        assertEquals(
            listOf(
                "朝華標題A.ttf" to "ZhaohuaMinA-Bold",
                "朝華打字機.ttf" to "ZhaohuaTypeWriter-Light",
                "汇文仿宋V1.002.TTF" to "HuiwenFangsong-Regular",
                "汇文港黑V1.001.TTF" to "HuiwenHKHei-Regular",
                "汇文明朝体.OTF" to "Huiwen-mincho",
                "汇文正楷V1.001.TTF" to "HuiwenZhengkai-Regular",
                "京華老宋体V3.0.TTF" to "KingHwaOldSong",
            ),
            pack.files.map { it.fileName to it.postScriptName },
        )
    }

    @Test
    fun assetUrlsPointAtTheReleaseAssets() {
        val pack = OptionalFontCatalog.pack("lxgw-wenkai")!!
        assertEquals(
            "https://github.com/zhuanshunjishi2017/markleaf/releases/download/1.7.2/MarkLeaf-fontpack-lxgw-wenkai.zip",
            OptionalFontCatalog.assetUrl(pack),
        )
    }

    // ---- @font-face 用到的族名与描述符 ----

    @Test
    fun fontFamiliesAreTheNamesTheStyleSheetsReference() {
        val serif = OptionalFontCatalog.pack("computer-modern")!!.files.first { it.fileName == "cmunrm.ttf" }
        assertEquals(listOf("CMU Serif", "Computer Modern", "Latin Modern Roman"), serif.families)
        val typewriter = OptionalFontCatalog.pack("computer-modern")!!.files.first { it.fileName == "cmuntt.ttf" }
        assertEquals(listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"), typewriter.families)
        val wenkai = OptionalFontCatalog.pack("lxgw-wenkai")!!.files.first { it.fileName == "LXGWWenKai-Regular.ttf" }
        assertEquals(listOf("LXGW WenKai", "霞鹜文楷"), wenkai.families)
        val wenkaiMono = OptionalFontCatalog.pack("lxgw-wenkai")!!.files.first { it.fileName == "LXGWWenKaiMono-Regular.ttf" }
        assertEquals(listOf("LXGW WenKai Mono"), wenkaiMono.families)
        // retro-print.css 先写英文族名、再写中文族名，两个都挂到同一个文件上
        val oldTypeface = OptionalFontCatalog.pack("old-typeface")!!
        fun file(name: String) = oldTypeface.files.first { it.fileName == name }
        assertEquals(listOf("KingHwaOldSong"), file("京華老宋体V3.0.TTF").families)
        assertEquals(listOf("Huiwen-mincho"), file("汇文明朝体.OTF").families)
        assertEquals(listOf("ZhaohuaMinA", "朝华标题A"), file("朝華標題A.ttf").families)
        assertEquals(listOf("ZhaohuaTypeWriter", "朝华打字机"), file("朝華打字機.ttf").families)
        assertEquals(listOf("Huiwen-HKHei", "汇文港黑"), file("汇文港黑V1.001.TTF").families)
        assertEquals(listOf("Huiwen-Fangsong", "汇文仿宋"), file("汇文仿宋V1.002.TTF").families)
        assertEquals(listOf("Huiwen-ZhengKai", "汇文正楷"), file("汇文正楷V1.001.TTF").families)
    }

    @Test
    fun noTwoFacesShareTheSameFamilyWeightAndStyle() {
        // 同一族名、同字重、同字形的两份 @font-face 会互相覆盖
        OptionalFontCatalog.packs.forEach { pack ->
            val descriptors = pack.files.filter { it.families.isNotEmpty() }
                .flatMap { file -> file.families.map { Triple(it, file.weight, file.style) } }
            val duplicates = descriptors.groupBy { it }.filterValues { it.size > 1 }.keys
            assertEquals("colliding @font-face descriptors in ${pack.id}: $duplicates", emptySet<Triple<String, String, String>>(), duplicates)
        }
    }

    @Test
    fun oldTypefaceWeightsAreTheFontsOwnWeights() {
        // 桌面靠系统按字重挑字形；安卓只有 @font-face 的描述符。照字体自己的
        // OS/2 usWeightClass 声明，标题才不会被浏览器再加一层假粗体
        val pack = OptionalFontCatalog.pack("old-typeface")!!
        fun weight(name: String) = pack.files.first { it.fileName == name }.weight
        assertEquals("bold", weight("朝華標題A.ttf"))
        assertEquals("300", weight("朝華打字機.ttf"))
        assertEquals("500", weight("汇文港黑V1.001.TTF"))
        assertEquals("500", weight("汇文仿宋V1.002.TTF"))
        assertEquals("500", weight("汇文正楷V1.001.TTF"))
        assertEquals("normal", weight("京華老宋体V3.0.TTF"))
        assertEquals("normal", weight("汇文明朝体.OTF"))
    }

    @Test
    fun onlyTheFacesCssCanAskForAreMappedToAFamily() {
        val modern = OptionalFontCatalog.pack("computer-modern")!!
        fun file(name: String) = modern.files.first { it.fileName == name }
        // 斜体由真正的 Italic 字形承担
        assertEquals("italic", file("cmunti.ttf").style)
        assertEquals("italic", file("cmunbi.ttf").style)
        assertEquals("bold", file("cmunbi.ttf").weight)
        // Slanted、Classical Italic、Upright Italic 是 Computer Modern 的另外几种字形，
        // 与 Italic 撞描述符；样式 css 也从不按名字请求它们，所以不挂接族名
        listOf("cmunsl.ttf", "cmunbl.ttf", "cmunci.ttf", "cmunui.ttf").forEach { name ->
            assertTrue("$name should not be mapped to a family", file(name).families.isEmpty())
        }
        // CMU Sans / Bright / Concrete 不在 latex.css 引用的族名里；变宽打字机与等宽的重复
        assertTrue(file("cmunss.ttf").families.isEmpty())
        assertTrue(file("cmunbmr.ttf").families.isEmpty())
        assertTrue(file("cmunorm.ttf").families.isEmpty())
        assertTrue(file("cmunvt.ttf").families.isEmpty())
        assertTrue(file("cmunvi.ttf").families.isEmpty())
        // 每个映射到族名的字体，描述符都是 CSS 能表达的常规值
        modern.files.filter { it.families.isNotEmpty() }.forEach { font ->
            assertTrue("${font.fileName}: ${font.weight}", font.weight in setOf("normal", "bold", "300", "500"))
            assertTrue("${font.fileName}: ${font.style}", font.style in setOf("normal", "italic"))
        }
    }

    // ---- 归档条目校验（与 macOS validatedArchiveEntries 同一规则）----

    private val modern = OptionalFontCatalog.pack("computer-modern")!!
    private val expectedEntries = modern.files.map { it.fileName } + modern.licenseFileName!!

    @Test
    fun acceptsAnArchiveThatMatchesTheManifest() {
        val validated = OptionalFontCatalog.validateArchiveEntries(expectedEntries, modern)
        assertEquals(modern.files.size, validated.fontEntries.size)
        assertEquals("SIL Open Font License.txt", validated.licenseEntry)
    }

    @Test
    fun acceptsNestedDirectoriesAndNonFontFiles() {
        val entries = expectedEntries.map { "ComputerModern/$it" } + listOf("ComputerModern/", "README.md", "docs/", "docs/README.md")
        val validated = OptionalFontCatalog.validateArchiveEntries(entries, modern)
        assertEquals("ComputerModern/SIL Open Font License.txt", validated.licenseEntry)
        assertEquals("ComputerModern/cmunrm.ttf", validated.fontEntries["cmunrm.ttf"])
    }

    @Test
    fun rejectsUnexpectedFontFiles() {
        assertThrows(OptionalFontCatalog.ArchiveError.UnexpectedFont::class.java) {
            OptionalFontCatalog.validateArchiveEntries(expectedEntries + "extra.ttf", modern)
        }
    }

    @Test
    fun rejectsMissingFontFiles() {
        assertThrows(OptionalFontCatalog.ArchiveError.MissingFonts::class.java) {
            OptionalFontCatalog.validateArchiveEntries(expectedEntries - "cmunrm.ttf", modern)
        }
    }

    @Test
    fun rejectsDuplicateFontFiles() {
        assertThrows(OptionalFontCatalog.ArchiveError.DuplicateFont::class.java) {
            OptionalFontCatalog.validateArchiveEntries(expectedEntries + "sub/cmunrm.ttf", modern)
        }
    }

    @Test
    fun rejectsMissingAndDuplicateLicenseFiles() {
        assertThrows(OptionalFontCatalog.ArchiveError.MissingLicense::class.java) {
            OptionalFontCatalog.validateArchiveEntries(expectedEntries - modern.licenseFileName!!, modern)
        }
        assertThrows(OptionalFontCatalog.ArchiveError.DuplicateLicense::class.java) {
            OptionalFontCatalog.validateArchiveEntries(expectedEntries + "copy/SIL Open Font License.txt", modern)
        }
    }

    @Test
    fun rejectsPathTraversalAndAbsoluteEntries() {
        val unsafe = listOf(
            "../evil.ttf",
            "fonts/../../evil.ttf",
            "/abs/cmunrm.ttf",
            "C:\\Windows\\evil.ttf",
            "fonts/./cmunrm.ttf",
        )
        unsafe.forEach { entry ->
            assertThrows("entry: $entry", OptionalFontCatalog.ArchiveError.UnsafeEntry::class.java) {
                OptionalFontCatalog.validateArchiveEntries(expectedEntries + entry, modern)
            }
        }
    }

    @Test
    fun refusesToValidateAPackThatIsNotInstallable() {
        // 清单里没有许可证出处的包（比如将来接入的、条款还没核清的字体）仍然拒绝
        val withheld = OptionalFontCatalog.pack("old-typeface")!!.copy(licenseName = null, licenseUrl = null)
        assertFalse(withheld.isInstallable)
        assertThrows(OptionalFontCatalog.ArchiveError.Unavailable::class.java) {
            OptionalFontCatalog.validateArchiveEntries(emptyList(), withheld)
        }
    }

    // ---- 不随附许可证文件的字体包（汇文/朝华）----

    private val oldTypeface = OptionalFontCatalog.pack("old-typeface")!!
    private val oldTypefaceEntries = listOf("MarkLeaf-fontpack-OldTypeface/") +
        oldTypeface.files.map { "MarkLeaf-fontpack-OldTypeface/${it.fileName}" }

    @Test
    fun acceptsAPackWithoutABundledLicenseFile() {
        val validated = OptionalFontCatalog.validateArchiveEntries(oldTypefaceEntries, oldTypeface)
        assertEquals(oldTypeface.files.associate { it.fileName to "MarkLeaf-fontpack-OldTypeface/${it.fileName}" }, validated.fontEntries)
        assertNull(validated.licenseEntry)
    }

    @Test
    fun aPackWithoutABundledLicenseStillNeedsEveryFont() {
        assertThrows(OptionalFontCatalog.ArchiveError.MissingFonts::class.java) {
            OptionalFontCatalog.validateArchiveEntries(oldTypefaceEntries - "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF", oldTypeface)
        }
        assertThrows(OptionalFontCatalog.ArchiveError.UnexpectedFont::class.java) {
            OptionalFontCatalog.validateArchiveEntries(oldTypefaceEntries + "MarkLeaf-fontpack-OldTypeface/朝華標題B.ttf", oldTypeface)
        }
    }

    @Test
    fun aPackThatDeclaresALicenseFileStillRequiresIt() {
        // 放开的只是「没有声明许可证文件」的包；声明了的照旧必须在归档里
        assertThrows(OptionalFontCatalog.ArchiveError.MissingLicense::class.java) {
            OptionalFontCatalog.validateArchiveEntries(modern.files.map { it.fileName }, modern)
        }
    }

    @Test
    fun sha256ComparisonIgnoresCase() {
        assertTrue(OptionalFontCatalog.validatesSha256(modern.sha256.uppercase(), modern))
        assertFalse(OptionalFontCatalog.validatesSha256("0".repeat(64), modern))
    }

    // ---- PostScript 名称读取 ----

    private var fontCounter = 0

    private fun writeFont(bytes: ByteArray): File {
        val file = temporaryFolder.newFile("font-${fontCounter++}.ttf")
        file.writeBytes(bytes)
        return file
    }

    @Test
    fun readsTheWindowsPostScriptName() {
        assertEquals("CMUSerif-Roman", FontNameReader.postScriptName(writeFont(buildTestFont("CMUSerif-Roman"))))
        assertEquals("LXGWWenKai-Medium", FontNameReader.postScriptName(writeFont(buildTestFont("LXGWWenKai-Medium"))))
    }

    @Test
    fun fallsBackToTheMacintoshRecord() {
        assertEquals("Fallback-Name", FontNameReader.postScriptName(writeFont(buildTestFont("Fallback-Name", includeWindowsRecord = false))))
    }

    @Test
    fun readsByNameTableOffsetNotFromFileStart() {
        // name 表排在大段字形数据之后：只读文件头的实现会读不到
        val font = buildTestFont("Far-Away-Name", padBeforeNameTable = 4_000_000)
        assertEquals("Far-Away-Name", FontNameReader.postScriptName(writeFont(font)))
    }

    @Test
    fun returnsNullForFilesThatAreNotSfntFonts() {
        assertNull(FontNameReader.postScriptName(writeFont("not a font at all".toByteArray())))
        assertNull(FontNameReader.postScriptName(writeFont(ByteArray(0))))
        // 合法 sfnt 头，但记录的 nameID 不是 6（PostScript 名称）
        assertNull(FontNameReader.postScriptName(writeFont(buildTestFont("Family-Name", nameId = 1))))
        assertNull(FontNameReader.postScriptName(File(temporaryFolder.root, "missing.ttf")))
    }

    @Test
    fun acceptsCffOpenTypeHeader() {
        val otf = buildTestFont("OTTO-Name")
        // 把 sfnt 版本改成 'OTTO'（CFF 轮廓的 OpenType）
        otf[0] = 'O'.code.toByte(); otf[1] = 'T'.code.toByte(); otf[2] = 'T'.code.toByte(); otf[3] = 'O'.code.toByte()
        assertEquals("OTTO-Name", FontNameReader.postScriptName(writeFont(otf)))
    }

    // ---- 缺字体判定（首选项里排版样式旁的提示）----

    @Test
    fun flagsThePackAStyleIsMissing() {
        val installed = mapOf(
            "computer-modern" to OptionalFontStore.Status.INSTALLED,
            "lxgw-wenkai" to OptionalFontStore.Status.MISSING,
            "old-typeface" to OptionalFontStore.Status.MISSING,
        )
        // LaTeX 的包已装：不提示
        assertEquals(emptyList<String>(), missingNames("latex", installed))
        // 笔记本的包未装：提示
        assertEquals(listOf("霞鹜文楷"), missingNames("notebook", installed))
        // 汇文/朝华现在可以安装了，未安装时同样给「印刷品(铅字排印)」标「缺字体」
        assertEquals(listOf("汇文/朝华字体"), missingNames("retro-print", installed))
    }

    @Test
    fun aPartiallyInstalledPackStillCountsAsMissing() {
        val partial = mapOf("computer-modern" to OptionalFontStore.Status.PARTIAL)
        assertEquals(listOf("Computer Modern"), missingNames("latex", partial))
    }

    @Test
    fun unavailablePacksNeverCountAsMissing() {
        // 不可自动安装的包没有可核对的字体清单，缺不缺无从判断：与桌面一致，不提示
        assertEquals(
            emptyList<String>(),
            missingNames(
                "retro-print",
                mapOf("old-typeface" to OptionalFontStore.Status.MISSING),
                listOf(oldTypeface.copy(unavailableReason = "fixture")),
            ),
        )
    }

    @Test
    fun anInstalledPackIsNotMissing() {
        val installed = mapOf("old-typeface" to OptionalFontStore.Status.INSTALLED)
        assertEquals(emptyList<String>(), missingNames("retro-print", installed))
    }

    @Test
    fun stylesWithoutFontPacksAreNeverFlagged() {
        assertEquals(emptyList<String>(), missingNames("serif", emptyMap()))
        assertEquals(emptyList<String>(), missingNames("", emptyMap()))
    }

    private fun missingNames(
        styleId: String,
        statuses: Map<String, OptionalFontStore.Status>,
        candidates: List<OptionalFontCatalog.Pack> = OptionalFontCatalog.packs,
    ) = OptionalFontCatalog.missingPacks(styleId, statuses, candidates).map { it.displayName }
}
