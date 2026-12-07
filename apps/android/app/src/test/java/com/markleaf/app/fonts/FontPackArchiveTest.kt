package com.markleaf.app.fonts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.nio.charset.Charset
import java.util.Random

/** FontPackArchive：条目名解码、按偏移取条目、长度与 CRC 核对、各种残缺归档的拒绝。 */
class FontPackArchiveTest {

    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private var fileCounter = 0

    private fun open(bytes: ByteArray): FontPackArchive = FontPackArchive(write(bytes))

    /** 每次都写一个新文件：同一个用例里常常要打开好几个不同的归档。 */
    private fun write(bytes: ByteArray): File =
        File(temporaryFolder.root, "pack-${fileCounter++}.zip").also { it.writeBytes(bytes) }

    private fun compressedSizeOf(bytes: ByteArray, path: String): Long =
        open(bytes).use { it.entry(path)!!.compressedSize }

    /** 把 [bytes] 里的 [path] 解出来，读成文本返回。 */
    private fun extract(bytes: ByteArray, path: String): String {
        open(bytes).use { archive ->
            val target = File(temporaryFolder.root, "out-${path.hashCode()}")
            archive.extract(archive.entry(path) ?: error("no entry $path"), target)
            return target.readText()
        }
    }

    // ---- 条目名 ----

    @Test
    fun theFixtureItselfIsAValidZipForJava() {
        // 测试用的手工 ZIP 先交给 java.util.zip.ZipFile 验一次：字段字节序、CRC、
        // 局部头都得是真的，否则后面的用例只是读取器和拼装器错得一致
        val zip = ZipFixture()
        val plain = ByteArray(70_000) { (it * 7).toByte() }
        zip.add("fonts/one.ttf", "stored".toByteArray())
        zip.add("fonts/two.otf", plain, deflated = true)
        write(zip.build()).let { file ->
            java.util.zip.ZipFile(file).use { javaZip ->
                assertEquals(listOf("fonts/one.ttf", "fonts/two.otf"), javaZip.entries().asSequence().map { it.name }.toList())
                assertEquals("stored", javaZip.getInputStream(javaZip.getEntry("fonts/one.ttf")).readBytes().decodeToString())
                assertTrue(plain.contentEquals(javaZip.getInputStream(javaZip.getEntry("fonts/two.otf")).readBytes()))
            }
        }
    }

    @Test
    fun javaZipFileCannotReadTheGbkEntryNames() {
        // 读取器存在的理由：同一个归档，java.util.zip.ZipFile 把 GBK 名字读成乱码。
        // 哪天 JDK 改了行为，这条会失败——那就说明前提变了，需要重新考虑
        val zip = ZipFixture()
        zip.add("MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF", "song".toByteArray(), nameEncoding = GB18030, utf8Flag = false)
        write(zip.build()).let { file ->
            // JDK 21 直接报 invalid CEN header；旧一些的实现读成带 U+FFFD 的乱码。两种都读不出
            val javaName = runCatching {
                java.util.zip.ZipFile(file).use { javaZip -> javaZip.entries().asSequence().single().name }
            }
            assertTrue("ZipFile 读出的名字: $javaName", javaName.getOrNull() != "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF")
        }
        open(zip.build()).use { archive ->
            assertEquals("MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF", archive.entries.single().name)
        }
    }

    @Test
    fun readsUtf8NamesWithOrWithoutTheFlag() {
        // 新工具打的包给非 ASCII 名字打 EFS 标志；纯 ASCII 的名字两种解码结果一样
        val zip = ZipFixture()
        zip.add("fonts/许可协议.txt", "ofl".toByteArray(), utf8Flag = true)
        zip.add("fonts/cmunrm.ttf", "roman".toByteArray(), utf8Flag = false)
        open(zip.build()).use { archive ->
            assertEquals(listOf("fonts/许可协议.txt", "fonts/cmunrm.ttf"), archive.entries.map { it.name })
        }
    }

    @Test
    fun decodesGbkNamesThatCarryNoUtf8Flag() {
        // 1.7.2 的汇文/朝华包就是这个形状：目录条目是纯 ASCII，字体名是 GBK，都没有
        // EFS 标志。java.util.zip.ZipFile 把没有标志的名字一律按 UTF-8 解码，读出来
        // 是带 U+FFFD 的乱码，按名字对清单必然失败
        val zip = ZipFixture()
        zip.addDirectory("MarkLeaf-fontpack-OldTypeface/", utf8Flag = false)
        zip.add("MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF", "song".toByteArray(), nameEncoding = GB18030, utf8Flag = false, deflated = true)
        zip.add("MarkLeaf-fontpack-OldTypeface/汇文明朝体.OTF", "mincho".toByteArray(), nameEncoding = GB18030, utf8Flag = false)
        val bytes = zip.build()
        open(bytes).use { archive ->
            assertEquals(
                listOf(
                    "MarkLeaf-fontpack-OldTypeface/",
                    "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF",
                    "MarkLeaf-fontpack-OldTypeface/汇文明朝体.OTF",
                ),
                archive.entries.map { it.name },
            )
            assertTrue(archive.entries[0].isDirectory)
            assertTrue(!archive.entries[1].isDirectory)
        }
        assertEquals("song", extract(bytes, "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF"))
        assertEquals("mincho", extract(bytes, "MarkLeaf-fontpack-OldTypeface/汇文明朝体.OTF"))
    }

    @Test
    fun rejectsAFlaggedNameThatIsNotUtf8() {
        // 声明了 UTF-8 却不是合法 UTF-8：不猜编码，直接当残缺归档
        val zip = ZipFixture()
        zip.add("fonts/朝華打字機.ttf", "x".toByteArray(), nameEncoding = GB18030, utf8Flag = true)
        val error = assertThrows(FontPackArchive.FormatException::class.java) { open(zip.build()) }
        assertTrue(error.message.orEmpty(), error.message.orEmpty().contains("UTF-8"))
    }

    @Test
    fun entryIsLookedUpByItsDecodedName() {
        val zip = ZipFixture()
        zip.add("a/one.txt", "1".toByteArray())
        zip.add("a/two.txt", "2".toByteArray())
        open(zip.build()).use { archive ->
            assertEquals("a/two.txt", archive.entry("a/two.txt")?.name)
            assertNull(archive.entry("a/three.txt"))
        }
    }

    // ---- 取条目 ----

    @Test
    fun extractsStoredAndDeflatedEntries() {
        val zip = ZipFixture()
        // 随机内容压不动，压缩前后都比解压缓冲（256 KB）大：输入输出都要分多块走
        val random = ByteArray(300_000)
        Random(7).nextBytes(random)
        zip.add("stored.bin", random)
        zip.add("deflated.bin", random, deflated = true)
        zip.add("empty.bin", ByteArray(0))
        open(zip.build()).use { archive ->
            for (name in listOf("stored.bin", "deflated.bin")) {
                val target = File(temporaryFolder.root, name)
                archive.extract(archive.entry(name)!!, target)
                assertTrue("$name 应原样解出", random.contentEquals(target.readBytes()))
            }
            val empty = File(temporaryFolder.root, "empty.bin")
            archive.extract(archive.entry("empty.bin")!!, empty)
            assertEquals(0, empty.length())
        }
    }

    @Test
    fun dataOffsetFollowsTheLocalHeaderNotTheCentralRecord() {
        // 汇文/朝华包里同一个条目两处的扩展字段长度不同；数据紧跟的是局部头
        val zip = ZipFixture()
        zip.add("a/font.ttf", "font".toByteArray(), localExtra = ByteArray(53), centralExtra = ByteArray(36))
        assertEquals("font", extract(zip.build(), "a/font.ttf"))
    }

    @Test
    fun directoryEntriesCannotBeExtracted() {
        val zip = ZipFixture()
        zip.addDirectory("fonts/")
        open(zip.build()).use { archive ->
            assertThrows(FontPackArchive.FormatException::class.java) {
                archive.extract(archive.entry("fonts/")!!, File(temporaryFolder.root, "dir"))
            }
        }
    }

    // ---- 残缺归档 ----

    @Test
    fun rejectsDataThatDoesNotMatchItsCrc() {
        val zip = ZipFixture()
        zip.add("a/font.ttf", "font-bytes".toByteArray())
        val bytes = zip.build()
        bytes[zip.dataOffsetOf("a/font.ttf")] = 'F'.code.toByte()
        val error = assertThrows(FontPackArchive.FormatException::class.java) { extract(bytes, "a/font.ttf") }
        assertTrue(error.message.orEmpty(), error.message.orEmpty().contains("CRC"))
    }

    @Test
    fun rejectsCorruptDeflateData() {
        val zip = ZipFixture()
        zip.add("a/font.ttf", ByteArray(100_000) { (it * 31).toByte() }, deflated = true)
        val bytes = zip.build()
        val offset = zip.dataOffsetOf("a/font.ttf") + 40
        bytes[offset] = (bytes[offset].toInt() xor 0x5A).toByte()
        assertThrows(IOException::class.java) { extract(bytes, "a/font.ttf") }
    }

    @Test
    fun rejectsADeflateStreamCutShort() {
        // 中央目录里声明的压缩大小比实际的流短：解到声明的长度时流还没结束
        val zip = ZipFixture()
        zip.add("a/font.ttf", ByteArray(100_000) { (it * 31).toByte() }, deflated = true)
        val bytes = zip.build()
        val declared = compressedSizeOf(bytes, "a/font.ttf")
        writeInt(bytes, zip.centralOffsetOf("a/font.ttf") + 20, declared - 9)
        val error = assertThrows(FontPackArchive.FormatException::class.java) { extract(bytes, "a/font.ttf") }
        assertTrue(error.message.orEmpty(), error.message.orEmpty().contains("shorter"))
    }

    @Test
    fun rejectsAnEntryWhoseDeclaredSizeIsWrong() {
        val zip = ZipFixture()
        zip.add("a/font.ttf", "font-bytes".toByteArray())
        val bytes = zip.build()
        // 压缩前大小多写了：数据读完了长度对不上
        writeInt(bytes, zip.centralOffsetOf("a/font.ttf") + 24, 99)
        val error = assertThrows(FontPackArchive.FormatException::class.java) { extract(bytes, "a/font.ttf") }
        assertTrue(error.message.orEmpty(), error.message.orEmpty().contains("size or CRC"))
    }

    @Test
    fun rejectsDataThatRunsPastTheEndOfTheFile() {
        val zip = ZipFixture()
        zip.add("a/font.ttf", "font-bytes".toByteArray())
        val bytes = zip.build()
        writeInt(bytes, zip.centralOffsetOf("a/font.ttf") + 20, 1_000_000)
        assertThrows(FontPackArchive.FormatException::class.java) { open(bytes) }
    }

    @Test
    fun rejectsZip64MarkersAndEncryptedEntries() {
        val zip = ZipFixture()
        zip.add("a/font.ttf", "x".toByteArray())
        zip.add("b/font.ttf", "y".toByteArray())
        val zip64 = zip.build()
        writeInt(zip64, zip.centralOffsetOf("a/font.ttf") + 20, 0xFFFF_FFFFL)
        assertThrows(FontPackArchive.FormatException::class.java) { open(zip64) }

        val encrypted = zip.build()
        writeShort(encrypted, zip.centralOffsetOf("b/font.ttf") + 8, 0x0001)
        assertThrows(FontPackArchive.FormatException::class.java) { open(encrypted) }
    }

    @Test
    fun rejectsUnsupportedCompressionMethods() {
        val zip = ZipFixture()
        zip.add("a/font.ttf", "x".toByteArray())
        val bytes = zip.build()
        writeShort(bytes, zip.centralOffsetOf("a/font.ttf") + 10, 12) // bzip2
        open(bytes).use { archive ->
            assertThrows(FontPackArchive.FormatException::class.java) {
                archive.extract(archive.entry("a/font.ttf")!!, File(temporaryFolder.root, "x"))
            }
        }
    }

    // ---- 尾部记录 ----

    @Test
    fun findsTheEndRecordBeforeAnArchiveComment() {
        // 注释里故意再放一个尾部记录的签名：只能认「后面正好剩下注释长度所指字节数」的那个
        val zip = ZipFixture()
        zip.add("a/font.ttf", "font".toByteArray())
        zip.comment = "PK\u0005\u0006 not the real record, just a comment".toByteArray()
        assertEquals("font", extract(zip.build(), "a/font.ttf"))
    }

    @Test
    fun rejectsAFileWithoutAnEndRecord() {
        assertThrows(FontPackArchive.FormatException::class.java) { open("not a zip at all".toByteArray()) }
        assertThrows(FontPackArchive.FormatException::class.java) { open(ByteArray(0)) }
        val zip = ZipFixture()
        zip.add("a/font.ttf", "font".toByteArray())
        val bytes = zip.build()
        // 尾部记录的注释长度与实际不符
        writeShort(bytes, bytes.size - 2, 5)
        assertThrows(FontPackArchive.FormatException::class.java) { open(bytes) }
    }

    /** 按 ZIP 的小端字节序改写一个字段。 */
    private fun writeInt(bytes: ByteArray, offset: Int, value: Long) {
        repeat(4) { index -> bytes[offset + index] = ((value ushr (8 * index)) and 0xFF).toByte() }
    }

    private fun writeShort(bytes: ByteArray, offset: Int, value: Int) {
        bytes[offset] = (value and 0xFF).toByte()
        bytes[offset + 1] = ((value ushr 8) and 0xFF).toByte()
    }

    companion object {
        private val GB18030: Charset = Charset.forName("GB18030")
    }
}
