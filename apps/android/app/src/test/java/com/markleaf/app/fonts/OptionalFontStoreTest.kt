package com.markleaf.app.fonts

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.Closeable
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketException
import java.nio.charset.Charset
import java.security.MessageDigest
import java.util.Collections
import kotlin.concurrent.thread

/** OptionalFontStore 的完整安装流程，对着本机的一个 HTTP 服务跑：下载 → SHA-256 →
 *  归档条目清单 → 逐个字体核对 PostScript 名称 → 整体换入。字体包按 1.7.2 的
 *  汇文/朝华包的形状造：条目名是 GBK、没有 EFS 标志、不随附许可证文件。 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class OptionalFontStoreTest {

    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val store = OptionalFontStore(context)
    private lateinit var server: OneFileServer

    @Before
    fun startServer() {
        server = OneFileServer()
    }

    @After
    fun stopServer() {
        server.close()
    }

    private fun url() = "http://127.0.0.1:${server.port}/fixture.zip"

    /** 一个只在测试里存在的字体包：两个字体（一个存储、一个 Deflate），名字与
     *  1.7.2 的汇文/朝华包同一形状。可以在清单里声明一个随附的许可证文件。 */
    private class FixturePack(private val withLicense: Boolean = false, songName: String = "FixtureSong") {
        val zip = ZipFixture()
        val songBytes = buildTestFont(songName)
        val minchoBytes = buildTestFont("FixtureMincho")

        init {
            zip.addDirectory("Fixture/", utf8Flag = false)
            zip.add("Fixture/京華老宋体V3.0.TTF", songBytes, nameEncoding = GB18030, utf8Flag = false)
            zip.add("Fixture/汇文明朝体.OTF", minchoBytes, nameEncoding = GB18030, utf8Flag = false, deflated = true)
            if (withLicense) zip.add("Fixture/OFL.txt", "license text".toByteArray(), utf8Flag = false)
        }

        val bytes = zip.build()
        val pack = OptionalFontCatalog.Pack(
            id = "fixture",
            styleId = "fixture-style",
            displayName = "Fixture",
            assetName = "fixture.zip",
            sha256 = sha256(bytes),
            licenseName = "Fixture License",
            licenseUrl = "https://example.com/license",
            licenseFileName = if (withLicense) "OFL.txt" else null,
            files = listOf(
                OptionalFontCatalog.FontFile("Fixture Song", "京華老宋体V3.0.TTF", "FixtureSong"),
                OptionalFontCatalog.FontFile("Fixture Mincho", "汇文明朝体.OTF", "FixtureMincho"),
            ),
        )
    }

    private fun serve(bytes: ByteArray) {
        server.served = bytes
    }

    private fun serve(fixture: FixturePack) = serve(fixture.bytes)

    private fun install(
        pack: OptionalFontCatalog.Pack,
        onProgress: (OptionalFontStore.Progress) -> Unit = {},
    ): OptionalFontStore.InstallResult = kotlinx.coroutines.runBlocking { store.install(pack, url(), onProgress) }

    private fun packDirectory() = File(context.filesDir, "Fonts/1.7.2/fixture")

    @Test
    fun installsAPackWhoseEntryNamesAreGbkAndThatHasNoLicenseFile() {
        val fixture = FixturePack()
        serve(fixture)
        assertEquals(OptionalFontStore.InstallResult.Installed("fixture"), install(fixture.pack))

        assertEquals(OptionalFontStore.Status.INSTALLED, store.status(fixture.pack))
        val song = File(packDirectory(), "京華老宋体V3.0.TTF")
        val mincho = File(packDirectory(), "汇文明朝体.OTF")
        assertArrayEquals(fixture.songBytes, song.readBytes())
        assertArrayEquals(fixture.minchoBytes, mincho.readBytes())
        // 包里没有随附许可证文件，安装目录里也不该凭空多出一个
        assertFalse(File(packDirectory(), OptionalFontStore.LICENSE_FILE).exists())
        // 下载的归档和半成品目录都不留
        assertFalse(File(context.cacheDir, "fontpacks/fixture").exists())
        assertFalse(File(context.filesDir, "Fonts/.incoming-fixture").exists())
    }

    @Test
    fun copiesABundledLicenseFileNextToTheFonts() {
        val fixture = FixturePack(withLicense = true)
        serve(fixture)
        assertEquals(OptionalFontStore.InstallResult.Installed("fixture"), install(fixture.pack))
        assertEquals("license text", File(packDirectory(), OptionalFontStore.LICENSE_FILE).readText())
    }

    @Test
    fun reportsDownloadAndVerificationProgress() {
        val fixture = FixturePack()
        serve(fixture)
        val progress = Collections.synchronizedList(ArrayList<OptionalFontStore.Progress>())
        install(fixture.pack) { progress += it }
        assertTrue("应上报下载进度: $progress", progress.any { it is OptionalFontStore.Progress.Downloading })
        // 两个字体各核对一次，最后一次是 2/2
        assertEquals(OptionalFontStore.Progress.Verifying(2, 2), progress.last())
    }

    @Test
    fun rejectsADownloadWhoseDigestDoesNotMatch() {
        val fixture = FixturePack()
        serve(fixture)
        val tampered = fixture.pack.copy(sha256 = "0".repeat(64))
        assertEquals(OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.CHECKSUM), install(tampered))
        assertEquals(OptionalFontStore.Status.MISSING, store.status(tampered))
        assertFalse(packDirectory().exists())
        assertFalse(File(context.cacheDir, "fontpacks/fixture").exists())
    }

    @Test
    fun reportsHttpFailuresAsNetworkErrors() {
        val fixture = FixturePack()
        serve(fixture)
        server.status = 404
        assertEquals(OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.NETWORK), install(fixture.pack))
        assertFalse(packDirectory().exists())
    }

    @Test
    fun refusesAPackThatIsNotInstallableWithoutDownloading() {
        val fixture = FixturePack()
        serve(fixture)
        val withheld = fixture.pack.copy(licenseName = null, licenseUrl = null)
        assertEquals(OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.UNAVAILABLE), install(withheld))
        assertTrue(server.requestedPaths.isEmpty())
    }

    @Test
    fun failsWhenAFontIsNotTheOneTheManifestNames() {
        // 条目名都对、摘要也对，但解出来的字体是别人的：整个包不装
        val impostor = FixturePack(songName = "SomeoneElse")
        serve(impostor.bytes)
        // 清单里写的仍是 FixtureSong
        val pack = FixturePack().pack.copy(sha256 = sha256(impostor.bytes))
        assertEquals(OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.ARCHIVE), install(pack))
        assertEquals(OptionalFontStore.Status.MISSING, store.status(pack))
        assertFalse(packDirectory().exists())
        assertFalse(File(context.filesDir, "Fonts/.incoming-fixture").exists())
    }

    @Test
    fun failsWhenTheArchiveHasAnUnknownFontOrLacksAManifestFont() {
        // 归档里多了一个清单不认识的字体
        val extra = FixturePack()
        extra.zip.add("Fixture/朝華標題A.ttf", buildTestFont("Extra"), nameEncoding = GB18030, utf8Flag = false)
        val extraBytes = extra.zip.build()
        serve(extraBytes)
        assertEquals(
            OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.ARCHIVE),
            install(FixturePack().pack.copy(sha256 = sha256(extraBytes))),
        )

        // 归档里少了一个清单要的字体
        val missing = ZipFixture()
        missing.add("Fixture/京華老宋体V3.0.TTF", buildTestFont("FixtureSong"), nameEncoding = GB18030, utf8Flag = false)
        val missingBytes = missing.build()
        serve(missingBytes)
        assertEquals(
            OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.ARCHIVE),
            install(FixturePack().pack.copy(sha256 = sha256(missingBytes))),
        )
        assertFalse(packDirectory().exists())
    }

    @Test
    fun failsWhenTheArchiveIsNotAReadableZip() {
        // 摘要与下载内容一致，但内容根本不是 ZIP
        val garbage = "PK\u0003\u0004 not really a zip".toByteArray()
        serve(garbage)
        assertEquals(
            OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.ARCHIVE),
            install(FixturePack().pack.copy(sha256 = sha256(garbage))),
        )
        assertFalse(packDirectory().exists())
    }

    @Test
    fun aFailedReinstallLeavesTheExistingInstallationUntouched() {
        val fixture = FixturePack()
        serve(fixture)
        install(fixture.pack)
        val before = File(packDirectory(), "京華老宋体V3.0.TTF").readBytes()

        // 清单多要一个归档里没有的字体：失败之后旧的那一份原样还在
        val pack = fixture.pack.copy(
            files = fixture.pack.files + OptionalFontCatalog.FontFile("Extra", "extra.ttf", "Extra"),
        )
        assertEquals(OptionalFontStore.InstallResult.Failed("fixture", OptionalFontStore.Reason.ARCHIVE), install(pack))
        assertArrayEquals(before, File(packDirectory(), "京華老宋体V3.0.TTF").readBytes())
        assertEquals(OptionalFontStore.Status.INSTALLED, store.status(fixture.pack))
    }

    @Test
    fun aPartiallyInstalledPackCanBeReinstalledAndUninstalled() {
        val fixture = FixturePack()
        serve(fixture)
        install(fixture.pack)
        File(packDirectory(), "汇文明朝体.OTF").delete()
        assertEquals(OptionalFontStore.Status.PARTIAL, store.status(fixture.pack))

        assertEquals(OptionalFontStore.InstallResult.Installed("fixture"), install(fixture.pack))
        assertEquals(OptionalFontStore.Status.INSTALLED, store.status(fixture.pack))

        store.uninstall(fixture.pack)
        assertEquals(OptionalFontStore.Status.MISSING, store.status(fixture.pack))
        assertFalse(packDirectory().exists())
    }

    companion object {
        private val GB18030: Charset = Charset.forName("GB18030")

        private fun sha256(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
    }
}

/** 本机的一个最小 HTTP 服务：对任何路径都回 [served]，状态码是 [status]。
 *  java.util.zip 之外这里也不用 JDK 自带的 HttpServer——安卓的编译目标看不到它。 */
private class OneFileServer : Closeable {
    private val serverSocket = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))

    val port: Int get() = serverSocket.localPort

    val requestedPaths: MutableList<String> = Collections.synchronizedList(ArrayList())

    @Volatile
    var served = ByteArray(0)

    @Volatile
    var status = 200

    private val worker = thread(isDaemon = true, name = "one-file-server") { serve() }

    private fun serve() {
        while (true) {
            val socket = try {
                serverSocket.accept()
            } catch (exception: SocketException) {
                break // closed
            }
            try {
                socket.use { client ->
                    client.soTimeout = 10_000
                    val input = client.getInputStream()
                    val requestLine = readLine(input) ?: return@use
                    while (readLine(input)?.isNotEmpty() == true) {
                        // 读完请求头再回，否则有些实现会以为连接被重置
                    }
                    requestedPaths += requestLine.split(' ').getOrNull(1).orEmpty()
                    val reason = if (status == 200) "OK" else "Not Found"
                    val body = if (status == 200) served else ByteArray(0)
                    val head = "HTTP/1.1 $status $reason\r\nContent-Type: application/zip\r\n" +
                        "Content-Length: ${body.size}\r\nConnection: close\r\n\r\n"
                    client.getOutputStream().use { output ->
                        output.write(head.toByteArray(Charsets.ISO_8859_1))
                        output.write(body)
                    }
                }
            } catch (exception: IOException) {
                // 客户端中途断开：下一位
            }
        }
    }

    /** 逐字节读到换行为止，不含行尾的 CR LF。 */
    private fun readLine(input: java.io.InputStream): String? {
        val line = StringBuilder()
        while (true) {
            val next = input.read()
            if (next < 0) return if (line.isEmpty()) null else line.toString()
            if (next == '\n'.code) return line.toString().removeSuffix("\r")
            line.append(next.toChar())
        }
    }

    override fun close() {
        serverSocket.close()
        worker.join(5_000)
    }
}
