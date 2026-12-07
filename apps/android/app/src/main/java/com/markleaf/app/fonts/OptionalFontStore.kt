package com.markleaf.app.fonts

import android.content.Context
import android.os.SystemClock
import android.util.Log
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** 可选字体的安装/卸载/状态。字体文件放在
 *  `filesDir/Fonts/<releaseTag>/<packId>/`，供 optionalFontFaces 生成 @font-face、
 *  EditorWebViewFactory 的拦截器供给。 */
internal class OptionalFontStore(private val context: Context) {
    /** 下载与安装的进度。 */
    sealed class Progress {
        data class Downloading(val read: Long, val total: Long) : Progress()
        data class Verifying(val done: Int, val total: Int) : Progress()
    }

    sealed class InstallResult {
        data class Installed(val packId: String) : InstallResult()
        data class Failed(val packId: String, val reason: Reason) : InstallResult()
    }

    /** NETWORK：下载没完成（超时、连不上、HTTP 错误）；IO：本地读写失败。 */
    enum class Reason { CHECKSUM, ARCHIVE, NETWORK, IO, UNAVAILABLE }

    enum class Status { MISSING, PARTIAL, INSTALLED }

    private val fontsRoot: File get() = File(context.filesDir, "Fonts/$FONT_RELEASE_DIR")

    fun packDirectory(packId: String): File = File(fontsRoot, packId)

    /** 当前安装状态：目录不存在 = 未安装；清单里的文件齐全 = 已安装；否则不完整。 */
    fun status(pack: OptionalFontCatalog.Pack): Status {
        if (!pack.isInstallable) return Status.MISSING
        val dir = packDirectory(pack.id)
        if (!dir.isDirectory) return Status.MISSING
        val present = pack.files.count { File(dir, it.fileName).isFile }
        return when (present) {
            0 -> Status.MISSING
            pack.files.size -> Status.INSTALLED
            else -> Status.PARTIAL
        }
    }

    fun uninstall(pack: OptionalFontCatalog.Pack) {
        packDirectory(pack.id).deleteRecursively()
    }

    /** 已安装包的字体文件及其清单元数据（供 @font-face 生成）。 */
    fun installedFontFiles(): List<Pair<OptionalFontCatalog.Pack, OptionalFontCatalog.FontFile>> =
        OptionalFontCatalog.packs.filter { status(it) == Status.INSTALLED }
            .flatMap { pack -> pack.files.map { pack to it } }

    /** 下载并安装一个字体包。校验链与桌面一致：ZIP 的 SHA-256 → 归档条目清单
     *  → 每个字体的 PostScript 名称。先装到临时目录、全部核对通过后再整体换入，
     *  任一步失败都不改动已有安装，也不留下半截文件。
     *
     *  [archiveUrl] 只给测试替换成本地地址；正式安装一律从清单写死的 Release 资产下载。 */
    suspend fun install(
        pack: OptionalFontCatalog.Pack,
        archiveUrl: String = OptionalFontCatalog.assetUrl(pack),
        onProgress: (Progress) -> Unit,
    ): InstallResult = withContext(Dispatchers.IO) {
        if (!pack.isInstallable) return@withContext InstallResult.Failed(pack.id, Reason.UNAVAILABLE)
        val staging = File(context.cacheDir, "fontpacks/${pack.id}")
        val incoming = File(context.filesDir, "Fonts/.incoming-${pack.id}")
        staging.deleteRecursively()
        incoming.deleteRecursively()
        staging.mkdirs()
        val archive = File(staging, pack.assetName)
        try {
            try {
                download(archiveUrl, archive, onProgress)
            } catch (exception: java.io.IOException) {
                // download 只在网络/HTTP 出错时抛 IOException，与后面的本地读写分开归类
                Log.w(TAG, "字体包下载失败: ${pack.id}: ${exception.message}")
                return@withContext InstallResult.Failed(pack.id, Reason.NETWORK)
            }
            if (!OptionalFontCatalog.validatesSha256(sha256(archive), pack)) {
                return@withContext InstallResult.Failed(pack.id, Reason.CHECKSUM)
            }
            // 归档读取器不用 java.util.zip.ZipFile：有的字体包条目名是 GBK 编码，
            // ZipFile 读成乱码就对不上清单（见 FontPackArchive）
            val zip = try {
                FontPackArchive(archive)
            } catch (exception: IOException) {
                return@withContext InstallResult.Failed(pack.id, Reason.ARCHIVE)
            }
            zip.use {
                val validated = try {
                    OptionalFontCatalog.validateArchiveEntries(zip.entries.map { it.name }, pack)
                } catch (exception: OptionalFontCatalog.ArchiveError) {
                    return@withContext InstallResult.Failed(pack.id, Reason.ARCHIVE)
                }
                incoming.mkdirs()
                val extracted = try {
                    extractEntries(zip, validated, pack, incoming, onProgress)
                } catch (exception: IOException) {
                    false
                }
                if (!extracted) {
                    incoming.deleteRecursively()
                    return@withContext InstallResult.Failed(pack.id, Reason.ARCHIVE)
                }
            }
            val target = packDirectory(pack.id)
            target.parentFile?.mkdirs()
            target.deleteRecursively()
            if (!incoming.renameTo(target)) {
                incoming.deleteRecursively()
                return@withContext InstallResult.Failed(pack.id, Reason.IO)
            }
            InstallResult.Installed(pack.id)
        } catch (exception: kotlinx.coroutines.CancellationException) {
            // 取消只丢弃本次的临时文件，不动已有安装
            incoming.deleteRecursively()
            throw exception
        } catch (exception: Exception) {
            incoming.deleteRecursively()
            Log.w(TAG, "字体包安装失败: ${pack.id}", exception)
            InstallResult.Failed(pack.id, Reason.IO)
        } finally {
            staging.deleteRecursively()
        }
    }

    /** 把清单里的字体（和随附的许可证，如果有）解到 [into]；每解出一个字体就核对
     *  PostScript 名称。条目的长度和 CRC 在解的时候由 FontPackArchive 核对。 */
    private fun extractEntries(
        zip: FontPackArchive,
        validated: OptionalFontCatalog.ValidatedArchive,
        pack: OptionalFontCatalog.Pack,
        into: File,
        onProgress: (Progress) -> Unit,
    ): Boolean {
        val expectedByName = pack.files.associateBy { it.fileName }
        val entries = validated.fontEntries.entries.toList()
        for ((index, entry) in entries.withIndex()) {
            val (fileName, entryPath) = entry
            val source = zip.entry(entryPath) ?: return false
            val output = File(into, fileName)
            zip.extract(source, output)
            onProgress(Progress.Verifying(index + 1, entries.size))
            if (FontNameReader.postScriptName(output) != expectedByName[fileName]?.postScriptName) {
                return false
            }
        }
        if (validated.licenseEntry != null) {
            zip.extract(zip.entry(validated.licenseEntry) ?: return false, File(into, LICENSE_FILE))
        }
        return true
    }

    private fun download(url: String, target: File, onProgress: (Progress) -> Unit) {
        var connection: HttpURLConnection? = null
        try {
            connection = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = CONNECT_TIMEOUT_MILLIS
                // readTimeout 计的是「两次读之间」的间隔，不是整个下载的时长；
                // 慢速链路上包越大读越慢，放宽到 60 秒避免慢网误判为断线
                readTimeout = READ_TIMEOUT_MILLIS
                instanceFollowRedirects = true
                setRequestProperty("User-Agent", "MarkLeaf-Android")
                setRequestProperty("Accept", "application/zip")
            }
            val code = connection.responseCode
            if (code != HttpURLConnection.HTTP_OK) throw IOException("HTTP $code")
            val total = connection.contentLengthLong
            connection.inputStream.use { input ->
                target.outputStream().use { output ->
                    val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
                    var read = 0L
                    // 进度按时间上报（至多每 200ms 一次）：慢速链路上若按块上报，
                    // 文字几秒才动一下，看起来像卡死
                    var lastReportAt = 0L
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        output.write(buffer, 0, count)
                        read += count
                        val now = SystemClock.elapsedRealtime()
                        if (now - lastReportAt >= PROGRESS_INTERVAL_MILLIS) {
                            lastReportAt = now
                            onProgress(Progress.Downloading(read, total))
                        }
                    }
                    onProgress(Progress.Downloading(read, total))
                }
            }
        } finally {
            connection?.disconnect()
        }
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(256 * 1024)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                digest.update(buffer, 0, count)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    companion object {
        private const val TAG = "MarkLeafFonts"
        /** 与桌面安装路径的版本目录一致（~/Library/Application Support/MarkLeaf/Fonts/1.7.2）。 */
        const val FONT_RELEASE_DIR = OptionalFontCatalog.releaseTag
        const val LICENSE_FILE = "LICENSE.txt"
        private const val CONNECT_TIMEOUT_MILLIS = 15_000
        private const val READ_TIMEOUT_MILLIS = 60_000
        private const val DOWNLOAD_BUFFER_BYTES = 64 * 1024
        private const val PROGRESS_INTERVAL_MILLIS = 200L
    }
}
