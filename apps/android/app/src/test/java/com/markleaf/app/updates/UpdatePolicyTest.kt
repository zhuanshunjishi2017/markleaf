package com.markleaf.app.updates

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** 检查更新的纯逻辑：版本比较、更新判定、安装包与校验值选择、跳过逻辑。 */
class UpdatePolicyTest {

    private fun release(tag: String, vararg assets: String, body: String? = null) = Release(
        tagName = tag,
        body = body,
        assets = assets.map { ReleaseAsset(name = it, browserDownloadUrl = "https://example.invalid/$it") },
    )

    @Test
    fun comparesNumericComponentsNotStrings() {
        // 字符串比较会把 "1.9" 排在 "1.10" 之后；必须按数值段比较
        assertTrue(UpdatePolicy.compareVersions("1.10", "1.9") > 0)
        assertTrue(UpdatePolicy.compareVersions("1.7.10", "1.7.9") > 0)
        assertEquals(0, UpdatePolicy.compareVersions("1.7.10", "1.7.10"))
        assertTrue(UpdatePolicy.compareVersions("1.8", "1.7.10") > 0)
    }

    @Test
    fun missingSegmentsCountAsZero() {
        assertEquals(0, UpdatePolicy.compareVersions("1.7", "1.7.0"))
        assertTrue(UpdatePolicy.compareVersions("1.7.1", "1.7") > 0)
    }

    @Test
    fun onlyLeadingDigitsOfEachSegmentCount() {
        // 与桌面 numericComponents 一致：每段只取开头的数字
        assertEquals(0, UpdatePolicy.compareVersions("1.7.10-beta", "1.7.10"))
        assertTrue(UpdatePolicy.compareVersions("1.7.10", "1.7.9rc1") > 0)
    }

    @Test
    fun newerRemoteTagMeansUpdateAvailable() {
        val release = release("1.8.0", "MarkLeaf-1.8.0-android.apk")
        assertEquals(
            UpdatePolicy.Availability.UPDATE_AVAILABLE,
            UpdatePolicy.availability(release, currentVersion = "1.7.10"),
        )
    }

    @Test
    fun sameOrOlderTagMeansUpToDate() {
        // Android 只按版本号判断：同版本号不比构建号（安装包的 versionCode 在发布
        // 流程里未被可靠设置）
        val same = release("1.7.10", "MarkLeaf-1.7.10-android.apk", "MarkLeaf-build-9999.txt")
        assertEquals(UpdatePolicy.Availability.UP_TO_DATE, UpdatePolicy.availability(same, currentVersion = "1.7.10"))
        val older = release("1.7.9", "MarkLeaf-1.7.9-android.apk")
        assertEquals(UpdatePolicy.Availability.UP_TO_DATE, UpdatePolicy.availability(older, currentVersion = "1.7.10"))
    }

    @Test
    fun picksTheAndroidApkByExactName() {
        val release = release(
            "1.8.0",
            "MarkLeaf-1.8.0-macos-arm64.dmg",
            "MarkLeaf-1.8.0-win-x64.exe",
            "MarkLeaf-1.8.0-android.apk",
        )
        assertEquals("MarkLeaf-1.8.0-android.apk", UpdatePolicy.apkAsset(release)?.name)
    }

    @Test
    fun returnsNullWhenReleaseHasNoAndroidApk() {
        val release = release("1.8.0", "MarkLeaf-1.8.0-macos-arm64.dmg")
        assertNull(UpdatePolicy.apkAsset(release))
        // 近似名不算命中：必须是精确的 MarkLeaf-<tag>-android.apk
        val lookalike = release("1.8.0", "MarkLeaf-1.8.0-android-debug.apk")
        assertNull(UpdatePolicy.apkAsset(lookalike))
    }

    @Test
    fun findsChecksumsAsset() {
        val release = release("1.8.0", "MarkLeaf-1.8.0-android.apk", "SHA256SUMS.txt")
        assertEquals("SHA256SUMS.txt", UpdatePolicy.checksumsAsset(release)?.name)
        assertNull(UpdatePolicy.checksumsAsset(release("1.8.0", "MarkLeaf-1.8.0-android.apk")))
    }

    @Test
    fun readsChecksumForExactFileNameOnly() {
        val older = "a".repeat(64)
        val newer = "0".repeat(63) + "1"
        val sums = """
            $older  MarkLeaf-1.7.1-android.apk
            $newer *MarkLeaf-1.7.10-android.apk
        """.trimIndent()
        // 「*」是 sha256sum 的二进制模式标记，文件名前带它也要认
        assertEquals(newer, UpdatePolicy.checksumFor(sums, "MarkLeaf-1.7.10-android.apk"))
        // 1.7.10 不能误匹配 1.7.1
        assertEquals(older, UpdatePolicy.checksumFor(sums, "MarkLeaf-1.7.1-android.apk"))
        assertNull(UpdatePolicy.checksumFor(sums, "MarkLeaf-1.7.100-android.apk"))
        assertNull(UpdatePolicy.checksumFor("", "MarkLeaf-1.7.10-android.apk"))
    }

    @Test
    fun skippedVersionOnlySilencesTheExactTag() {
        val release = release("1.8.0")
        assertTrue(UpdatePolicy.shouldSkipAutomatic(release, skippedVersion = "1.8.0"))
        assertFalse(UpdatePolicy.shouldSkipAutomatic(release, skippedVersion = "1.7.9"))
        assertFalse(UpdatePolicy.shouldSkipAutomatic(release, skippedVersion = null))
    }

    @Test
    fun releaseNotesTakeFirstLinesAndCapLength() {
        val body = """
            ## 新增
            - 第一项
            - 第二项

            ## 更改
            - 第三项
        """.trimIndent()
        // 与桌面 preview(_:) 一致：Markdown 标题井号原样保留，只去掉首尾空白和空行
        assertEquals("## 新增\n- 第一项\n- 第二项\n## 更改\n- 第三项", UpdatePolicy.releaseNotes(body))
        assertEquals("", UpdatePolicy.releaseNotes(null))
    }

    @Test
    fun longReleaseNotesAreCutWithAnEllipsis() {
        // 每行足够长，使 6 行合计超过 280 个字符
        val line = "x".repeat(100)
        val notes = UpdatePolicy.releaseNotes((1..10).joinToString("\n") { line })
        // 桌面：前 277 个字符 + 「…」
        assertEquals(278, notes.length)
        assertTrue(notes.endsWith("…"))
        assertTrue(notes.startsWith(line))
    }

    @Test
    fun parsesRealGithubReleaseShape() {
        val json = Json { ignoreUnknownKeys = true }
        val text = """
            {"tag_name":"1.7.9","name":"1.7.9","draft":false,"prerelease":false,
             "body":"- 修复若干问题","assets":[
               {"name":"MarkLeaf-1.7.9-android.apk","browser_download_url":"https://gh/MarkLeaf-1.7.9-android.apk","size":1},
               {"name":"MarkLeaf-build-959.txt","browser_download_url":"https://gh/MarkLeaf-build-959.txt"}]}
        """.trimIndent()
        val release = UpdatePolicy.parse(json, text)
        assertEquals("1.7.9", release.tagName)
        assertEquals(2, release.assets.size)
        assertEquals("https://gh/MarkLeaf-1.7.9-android.apk", UpdatePolicy.apkAsset(release)?.browserDownloadUrl)
    }

    @Test
    fun releasePageUrlPointsAtTheTag() {
        assertEquals(
            "https://github.com/zhuanshunjishi2017/markleaf/releases/tag/1.8.0",
            UpdatePolicy.releasePageUrl("1.8.0"),
        )
    }
}
