package com.markleaf.app.fonts

import java.io.Closeable
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction
import java.util.zip.CRC32
import java.util.zip.DataFormatException
import java.util.zip.Inflater

/** 字体包 ZIP 的读取器：自己解析中央目录，按偏移取出单个条目。
 *
 *  不用 java.util.zip.ZipFile，是因为 1.7.2 的汇文/朝华包在中文 Windows 上打的，
 *  条目名是 GBK 编码且没有 UTF-8 标志（EFS）。ZipFile 把没有标志的名字一律按
 *  UTF-8 解码，读出来是乱码，按名字对清单必然失败。这里按字节读名字：有标志、
 *  或本身是合法 UTF-8 的按 UTF-8，否则按 GB18030（GBK 的超集）。
 *
 *  只支持字体包用得到的那一部分 ZIP：单卷、非 Zip64、未加密、存储或 Deflate。
 *  整个归档的 SHA-256 在解析之前已经核对过（见 OptionalFontStore），所以这里
 *  只防越界和截断。不是线程安全的：seek 是有状态的，一次只能有一个条目在解。 */
internal class FontPackArchive(file: File) : Closeable {
    class FormatException(message: String) : IOException(message)

    class Entry internal constructor(
        /** 解码后的条目路径；目录条目以「/」结尾。 */
        val name: String,
        /** 解压后的字节数。 */
        val size: Long,
        val compressedSize: Long,
        val crc: Long,
        val method: Int,
        internal val dataOffset: Long,
    ) {
        val isDirectory: Boolean get() = name.endsWith("/")
    }

    private val input = RandomAccessFile(file, "r")

    /** 中央目录里的全部条目（含目录条目），按归档内的顺序。 */
    val entries: List<Entry> = try {
        readCentralDirectory()
    } catch (exception: Exception) {
        // 构造失败就没有人来 close：先把文件句柄放掉再抛
        input.close()
        throw exception
    }

    fun entry(path: String): Entry? = entries.firstOrNull { it.name == path }

    /** 把条目解到 [target]（覆盖已有文件），解完核对长度与 CRC-32。 */
    fun extract(entry: Entry, target: File) {
        target.outputStream().use { extract(entry, it) }
    }

    /** 把条目解到 [output]。条目的压缩数据从头读到尾必须正好是 compressedSize
     *  个字节，解出来正好 size 个字节、CRC-32 相符，任何一处不对都抛异常。 */
    fun extract(entry: Entry, output: OutputStream) {
        if (entry.isDirectory) throw FormatException("cannot extract a directory entry: ${entry.name}")
        input.seek(entry.dataOffset)
        var remaining = entry.compressedSize
        val crc = CRC32()
        var written = 0L
        val buffer = ByteArray(BUFFER_BYTES)
        when (entry.method) {
            METHOD_STORED -> {
                while (remaining > 0) {
                    val count = readChunk(buffer, remaining)
                    output.write(buffer, 0, count)
                    crc.update(buffer, 0, count)
                    written += count
                    remaining -= count
                }
            }
            METHOD_DEFLATED -> {
                val inflater = Inflater(true)
                val plain = ByteArray(BUFFER_BYTES)
                try {
                    while (!inflater.finished()) {
                        if (inflater.needsInput()) {
                            val count = readChunk(buffer, remaining)
                            remaining -= count
                            inflater.setInput(buffer, 0, count)
                        }
                        if (inflater.needsDictionary()) {
                            throw FormatException("deflate data in ${entry.name} needs a preset dictionary")
                        }
                        val produced = inflater.inflate(plain)
                        output.write(plain, 0, produced)
                        crc.update(plain, 0, produced)
                        written += produced
                        if (written > entry.size) {
                            throw FormatException("${entry.name}: inflated data is larger than the directory says")
                        }
                    }
                    if (remaining != 0L) {
                        throw FormatException("deflate data in ${entry.name} ended before its declared size")
                    }
                } catch (exception: DataFormatException) {
                    throw FormatException("corrupt deflate data in ${entry.name}: ${exception.message}")
                } finally {
                    inflater.end()
                }
            }
            else -> throw FormatException("unsupported compression method ${entry.method} in ${entry.name}")
        }
        if (written != entry.size || crc.value != entry.crc) {
            throw FormatException("${entry.name}: size or CRC-32 does not match the directory")
        }
    }

    override fun close() {
        input.close()
    }

    /** 从当前偏移读最多 [remaining] 个字节；归档在声明的大小之前就到头了就抛异常。 */
    private fun readChunk(buffer: ByteArray, remaining: Long): Int {
        if (remaining <= 0) throw FormatException("entry data is shorter than the directory says")
        val count = input.read(buffer, 0, minOf(buffer.size.toLong(), remaining).toInt())
        if (count <= 0) throw FormatException("archive is shorter than the directory says")
        return count
    }

    private fun readCentralDirectory(): List<Entry> {
        val endRecord = findEndOfCentralDirectory()
        if (readU16(endRecord + 4) != 0 || readU16(endRecord + 6) != 0) {
            throw FormatException("multi-volume archives are not supported")
        }
        val count = readU16(endRecord + 10)
        val directorySize = readU32(endRecord + 12)
        val directoryOffset = readU32(endRecord + 16)
        if (count == UNSIGNED_MAX_16 || directorySize == UNSIGNED_MAX_32 || directoryOffset == UNSIGNED_MAX_32) {
            throw FormatException("Zip64 archives are not supported")
        }
        if (directoryOffset + directorySize > endRecord) {
            throw FormatException("central directory lies outside the archive")
        }

        val directory = readBytes(directoryOffset, directorySize.toInt())
        val entries = ArrayList<Entry>(count)
        var position = 0
        repeat(count) {
            if (position + CENTRAL_DIRECTORY_HEADER_BYTES > directory.size) {
                throw FormatException("central directory is truncated")
            }
            if (readU32(directory, position) != CENTRAL_DIRECTORY_SIGNATURE) {
                throw FormatException("bad central directory entry")
            }
            val flags = readU16(directory, position + 8)
            val method = readU16(directory, position + 10)
            val crc = readU32(directory, position + 16)
            val compressedSize = readU32(directory, position + 20)
            val size = readU32(directory, position + 24)
            val nameLength = readU16(directory, position + 28)
            val extraLength = readU16(directory, position + 30)
            val commentLength = readU16(directory, position + 32)
            val localHeaderOffset = readU32(directory, position + 42)
            val recordEnd = position + CENTRAL_DIRECTORY_HEADER_BYTES + nameLength + extraLength + commentLength
            if (recordEnd > directory.size) throw FormatException("central directory is truncated")
            if (flags and FLAG_ENCRYPTED != 0) throw FormatException("encrypted entries are not supported")
            if (compressedSize == UNSIGNED_MAX_32 || size == UNSIGNED_MAX_32 || localHeaderOffset == UNSIGNED_MAX_32) {
                throw FormatException("Zip64 archives are not supported")
            }
            val name = decodeEntryName(directory, position + CENTRAL_DIRECTORY_HEADER_BYTES, nameLength, flags and FLAG_UTF8 != 0)
            if (name.isEmpty()) throw FormatException("empty entry name")
            val dataOffset = localDataOffset(localHeaderOffset)
            if (dataOffset + compressedSize > input.length()) throw FormatException("entry data lies outside the archive")
            entries += Entry(name, size, compressedSize, crc, method, dataOffset)
            position = recordEnd
        }
        if (position != directory.size) throw FormatException("central directory size does not match its entries")
        return entries
    }

    /** 尾部记录（PK\x05\x06）后面可以跟一段注释，注释里也可能出现同样的签名。
     *  所以从后往前找，取「后面正好剩下注释长度所指字节数」的那一个。 */
    private fun findEndOfCentralDirectory(): Long {
        val length = input.length()
        val tailStart = maxOf(0L, length - MAX_COMMENT_BYTES - END_OF_CENTRAL_DIRECTORY_BYTES)
        val tail = readBytes(tailStart, (length - tailStart).toInt())
        var index = tail.size - END_OF_CENTRAL_DIRECTORY_BYTES
        while (index >= 0) {
            if (readU32(tail, index) == END_OF_CENTRAL_DIRECTORY_SIGNATURE) {
                val commentLength = readU16(tail, index + 20)
                if (index + END_OF_CENTRAL_DIRECTORY_BYTES + commentLength == tail.size) return tailStart + index
            }
            index--
        }
        throw FormatException("no end of central directory record")
    }

    /** 条目的数据紧跟在它自己的局部头后面；局部头里的名字长度、扩展字段长度
     *  可以和中央目录里的不同（汇文/朝华包两处的扩展字段就不一样长），必须单独读。 */
    private fun localDataOffset(localHeaderOffset: Long): Long {
        if (readU32(localHeaderOffset) != LOCAL_FILE_HEADER_SIGNATURE) {
            throw FormatException("bad local file header")
        }
        val nameLength = readU16(localHeaderOffset + 26)
        val extraLength = readU16(localHeaderOffset + 28)
        return localHeaderOffset + LOCAL_FILE_HEADER_BYTES + nameLength + extraLength
    }

    private fun decodeEntryName(raw: ByteArray, offset: Int, length: Int, utf8Flagged: Boolean): String {
        val bytes = raw.copyOfRange(offset, offset + length)
        val decoder = Charsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
        return try {
            decoder.decode(ByteBuffer.wrap(bytes)).toString()
        } catch (exception: CharacterCodingException) {
            if (utf8Flagged) throw FormatException("entry name flagged UTF-8 is not valid UTF-8")
            String(bytes, GB18030)
        }
    }

    private fun readU16(bytes: ByteArray, offset: Int): Int {
        if (offset < 0 || offset + 2 > bytes.size) throw FormatException("record is truncated")
        return (bytes[offset].toInt() and 0xFF) or ((bytes[offset + 1].toInt() and 0xFF) shl 8)
    }

    private fun readU32(bytes: ByteArray, offset: Int): Long {
        if (offset < 0 || offset + 4 > bytes.size) throw FormatException("record is truncated")
        var value = 0L
        for (index in 0 until 4) value = value or ((bytes[offset + index].toLong() and 0xFF) shl (8 * index))
        return value
    }

    private fun readU16(at: Long): Int {
        if (at < 0 || at + 2 > input.length()) throw FormatException("record lies outside the archive")
        input.seek(at)
        return input.readUnsignedByte() or (input.readUnsignedByte() shl 8)
    }

    private fun readU32(at: Long): Long {
        if (at < 0 || at + 4 > input.length()) throw FormatException("record lies outside the archive")
        input.seek(at)
        var value = 0L
        repeat(4) { index -> value = value or (input.readUnsignedByte().toLong() shl (8 * index)) }
        return value
    }

    private fun readBytes(at: Long, length: Int): ByteArray {
        if (at < 0 || length < 0 || at + length > input.length()) throw FormatException("record lies outside the archive")
        val bytes = ByteArray(length)
        input.seek(at)
        input.readFully(bytes)
        return bytes
    }

    companion object {
        private const val LOCAL_FILE_HEADER_SIGNATURE = 0x04034B50L // PK\x03\x04
        private const val CENTRAL_DIRECTORY_SIGNATURE = 0x02014B50L // PK\x01\x02
        private const val END_OF_CENTRAL_DIRECTORY_SIGNATURE = 0x06054B50L // PK\x05\x06
        private const val LOCAL_FILE_HEADER_BYTES = 30
        private const val CENTRAL_DIRECTORY_HEADER_BYTES = 46
        private const val END_OF_CENTRAL_DIRECTORY_BYTES = 22
        private const val MAX_COMMENT_BYTES = 0xFFFF
        private const val UNSIGNED_MAX_16 = 0xFFFF
        private const val UNSIGNED_MAX_32 = 0xFFFF_FFFFL

        /** 通用位标志：bit 0 加密，bit 11 名字是 UTF-8（EFS）。 */
        private const val FLAG_ENCRYPTED = 0x0001
        private const val FLAG_UTF8 = 0x0800

        private const val METHOD_STORED = 0
        private const val METHOD_DEFLATED = 8

        private val GB18030: Charset = Charset.forName("GB18030")
        private const val BUFFER_BYTES = 256 * 1024
    }
}
