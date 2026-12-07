package com.markleaf.app.fonts

/** 可选字体包清单的类型与校验规则。清单本身（releaseTag 和 packs）在
 *  OptionalFontCatalogGenerated.kt 里，由三端共用的 packages/optional-fonts/catalog.json
 *  生成——macOS 和 Windows 读的是同一份清单，所以字体包不在这里手写。
 *
 *  安卓不能安装系统字体：字体包下载到应用私有目录，由 WebView 拦截器供给，
 *  用 @font-face 挂到样式 css 已引用的字体族名上，只对 MarkLeaf 自己生效。 */
internal object OptionalFontCatalog {
    const val releaseTag = GENERATED_OPTIONAL_FONT_RELEASE_TAG

    /** 字体文件。fileName 既是它在字体包里的条目名，也是安装到本机后的文件名。
     *  families 是样式 css 引用它的字体族名；为空表示该字体属于字体包但没有对应的
     *  CSS 描述符（哪些字体是这样、为什么，记在 catalog.json 里），这些字体照样安装
     *  ——完整性校验要求清单里的文件齐全——只是不生成 @font-face。
     *  weight / style 是 CSS 描述符，同一族名下不得重复；weight 取字体自己的
     *  字重（OS/2 usWeightClass），桌面靠系统按字重挑字形，安卓靠这个描述符。 */
    data class FontFile(
        val displayName: String,
        val fileName: String,
        val postScriptName: String,
        val families: List<String> = emptyList(),
        val weight: String = "normal",
        val style: String = "normal",
    )

    /** licenseFileName 是字体包里随附的许可证文件的名字，安装时随字体一起解出来；
     *  为 null 表示包里没有许可证文件（1.7.2 的汇文/朝华包就是），条款只以
     *  licenseUrl 指向的作者授权页为准。 */
    data class Pack(
        val id: String,
        val styleId: String,
        val displayName: String,
        val assetName: String,
        val sha256: String,
        val licenseName: String?,
        val licenseUrl: String?,
        val licenseFileName: String?,
        val files: List<FontFile>,
        val unavailableReason: String? = null,
    ) {
        // 安装的依据是「有许可证名、有条款出处」；包里是否随附许可证文件不影响
        val isInstallable: Boolean
            get() = unavailableReason == null && licenseName != null && licenseUrl != null && files.isNotEmpty()
    }

    val packs: List<Pack> get() = generatedOptionalFontPacks

    fun pack(id: String): Pack? = packs.firstOrNull { it.id == id }

    fun packsForStyle(styleId: String): List<Pack> = packs.filter { it.styleId == styleId }

    /** 某排版样式缺少的字体包（与 macOS CurrentStyleFontNotice 同一规则）：该样式的包里
     *  未安装或不完整的那些。不可自动安装的包没有可核对的字体清单，缺不缺无从
     *  判断，不计入。 */
    fun missingPacks(
        styleId: String,
        statuses: Map<String, OptionalFontStore.Status>,
        candidates: List<Pack> = packs,
    ): List<Pack> =
        candidates.filter { pack ->
            pack.styleId == styleId && pack.isInstallable &&
                statuses[pack.id] != OptionalFontStore.Status.INSTALLED
        }

    fun assetUrl(pack: Pack): String =
        "https://github.com/zhuanshunjishi2017/markleaf/releases/download/$releaseTag/${pack.assetName}"

    fun validatesSha256(actual: String, pack: Pack): Boolean =
        actual.equals(pack.sha256, ignoreCase = true)

    /** 归档条目校验结果：字体文件名 → 归档内路径；许可证文件的归档内路径
     *  （字体包没有随附许可证文件时为 null）。 */
    data class ValidatedArchive(val fontEntries: Map<String, String>, val licenseEntry: String?)

    /** 出错对象用属性带着：测试要拿它和共用的样本逐项比对，不能靠解析 message。 */
    sealed class ArchiveError(message: String) : Exception(message) {
        class Unavailable(val packId: String) : ArchiveError("pack not installable: $packId")
        class UnsafeEntry(val entry: String) : ArchiveError("unsafe archive entry: $entry")
        class UnexpectedFont(val fileName: String) : ArchiveError("unexpected font file: $fileName")
        class DuplicateFont(val fileName: String) : ArchiveError("duplicate font file: $fileName")
        class MissingFonts(val fileNames: List<String>) : ArchiveError("missing font files: $fileNames")
        class MissingLicense(val fileName: String) : ArchiveError("missing license file: $fileName")
        class DuplicateLicense(val fileName: String) : ArchiveError("duplicate license file: $fileName")
    }

    /** 校验归档的条目清单（与 macOS validatedArchiveEntries 同一规则）：
     *  路径不得逃逸、字体文件名须与清单完全一致（多/少/重名都拒绝）、
     *  清单声明了许可证文件的必须在归档里且只有一个；没有声明的（汇文/朝华）
     *  不要求，归档里即使有同名以外的说明文件也只当普通文件忽略。 */
    fun validateArchiveEntries(archiveEntries: List<String>, pack: Pack): ValidatedArchive {
        if (!pack.isInstallable) throw ArchiveError.Unavailable(pack.id)
        val expectedLicense = pack.licenseFileName
        val expected = pack.files.map { it.fileName }.toSet()
        val matched = linkedMapOf<String, String>()
        var licenseEntry: String? = null
        for (rawEntry in archiveEntries) {
            validateArchivePath(rawEntry)
            if (rawEntry.endsWith("/")) continue
            val fileName = rawEntry.substringAfterLast('/')
            if (fileName == expectedLicense) {
                if (licenseEntry != null) throw ArchiveError.DuplicateLicense(expectedLicense)
                licenseEntry = rawEntry
                continue
            }
            val extension = fileName.substringAfterLast('.', "").lowercase()
            if (extension !in setOf("ttf", "otf", "ttc", "otc")) continue
            if (fileName !in expected) throw ArchiveError.UnexpectedFont(fileName)
            if (matched.containsKey(fileName)) throw ArchiveError.DuplicateFont(fileName)
            matched[fileName] = rawEntry
        }
        val missing = expected - matched.keys
        if (missing.isNotEmpty()) throw ArchiveError.MissingFonts(missing.sorted())
        if (licenseEntry == null && expectedLicense != null) throw ArchiveError.MissingLicense(expectedLicense)
        return ValidatedArchive(matched, licenseEntry)
    }

    private fun validateArchivePath(entry: String) {
        val components = entry.split("/")
        val unsafe = components.any { it == ".." || it == "." }
        val safe = entry.isNotEmpty() && !entry.contains('\\') && !entry.contains(':') &&
            !entry.startsWith("/") && !entry.contains('\u0000') && !unsafe
        if (!safe) throw ArchiveError.UnsafeEntry(entry)
    }
}
