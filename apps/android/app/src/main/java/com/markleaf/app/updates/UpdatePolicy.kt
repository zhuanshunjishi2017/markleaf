package com.markleaf.app.updates

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** GitHub Release 里检查更新用到的字段（与桌面 UpdateCheckService.Release 同形）。 */
@Serializable
internal data class ReleaseAsset(
    val name: String,
    @SerialName("browser_download_url") val browserDownloadUrl: String,
    val size: Long = 0,
)

@Serializable
internal data class Release(
    @SerialName("tag_name") val tagName: String,
    val name: String? = null,
    val body: String? = null,
    val assets: List<ReleaseAsset> = emptyList(),
)

/** 检查更新的纯逻辑：版本比较、更新判定、安装包选择。不依赖 Android 框架，
 *  与桌面 UpdateCheckService 的同名函数同一算法。 */
internal object UpdatePolicy {
    const val API_URL = "https://api.github.com/repos/zhuanshunjishi2017/markleaf/releases/latest"
    const val RELEASES_URL = "https://github.com/zhuanshunjishi2017/markleaf/releases"

    fun releasePageUrl(tag: String): String = "$RELEASES_URL/tag/$tag"

    /** 版本号比较：按 "." 分段数值比较，缺段视为 0，每段只取开头的数字
     *  （"1.10.2" > "1.9.9"；"1.7.10-beta" 的末段按 10 计）。 */
    fun compareVersions(left: String, right: String): Int {
        val a = numericComponents(left)
        val b = numericComponents(right)
        val count = maxOf(a.size, b.size)
        for (i in 0 until count) {
            val av = a.getOrNull(i) ?: 0
            val bv = b.getOrNull(i) ?: 0
            if (av != bv) return av.compareTo(bv)
        }
        return 0
    }

    fun isNewerVersion(released: String, current: String): Boolean =
        compareVersions(released, current) > 0

    private fun numericComponents(version: String): List<Long> =
        version.split(".").map { part ->
            part.takeWhile { it.isDigit() }.toLongOrNull() ?: 0L
        }

    /** Android 安装包的资产名：MarkLeaf-<版本>-android.apk。 */
    fun expectedApkName(tag: String): String = "MarkLeaf-$tag-android.apk"

    /** 从 release 资产里挑 Android 安装包（名称精确匹配）。 */
    fun apkAsset(release: Release): ReleaseAsset? =
        release.assets.firstOrNull { it.name == expectedApkName(release.tagName) }

    /** SHA256SUMS.txt 资产（用于校验下载的 APK）。 */
    fun checksumsAsset(release: Release): ReleaseAsset? =
        release.assets.firstOrNull { it.name == "SHA256SUMS.txt" }

    /** 从 SHA256SUMS.txt 内容里取某个文件名的校验值；找不到返回 null。
     *  每行格式：`<sha256>  <文件名>` 或 `<sha256> *<文件名>`。文件名须整段相等，
     *  避免 `MarkLeaf-1.7.1-android.apk` 误匹配 `…-1.7.10-…`。 */
    fun checksumFor(sums: String, fileName: String): String? =
        sums.lineSequence()
            .map { it.trim().split(Regex("\\s+"), limit = 2) }
            .firstOrNull { parts -> parts.size == 2 && parts[1].removePrefix("*") == fileName }
            ?.get(0)
            ?.lowercase()

    enum class Availability { UPDATE_AVAILABLE, UP_TO_DATE }

    /** 与桌面不同：Android 只按版本号判断。桌面在同版本号时还会比对构建号
     *  （MarkLeaf-build-<n>.txt），但安卓安装包的 versionCode 在发布流程里
     *  未被可靠设置，同版本号比构建号没有依据。 */
    fun availability(release: Release, currentVersion: String): Availability =
        if (isNewerVersion(release.tagName, currentVersion)) Availability.UPDATE_AVAILABLE
        else Availability.UP_TO_DATE

    /** 更新说明：取 release body 的前 [maxLines] 个非空行（每行去首尾空白），
     *  超过 [maxLength] 个字符时截断并加省略号。与桌面 preview(_:) 同一算法。 */
    fun releaseNotes(body: String?, maxLines: Int = 6, maxLength: Int = 280): String {
        val joined = body.orEmpty().lines()
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .take(maxLines)
            .joinToString("\n")
        if (joined.length <= maxLength) return joined
        // 桌面取前 maxLength-3 个字符再加「…」
        return joined.take(maxLength - 3) + "…"
    }

    /** 自动检查是否该静默跳过这个版本（用户点过「跳过此版本」）。 */
    fun shouldSkipAutomatic(release: Release, skippedVersion: String?): Boolean =
        skippedVersion != null && release.tagName == skippedVersion

    fun parse(json: Json, text: String): Release = json.decodeFromString(Release.serializer(), text)
}
