package com.markleaf.app.fonts

import java.io.ByteArrayOutputStream
import java.nio.charset.Charset
import java.util.zip.CRC32
import java.util.zip.Deflater

/** 测试用的手工 ZIP 拼装器。不用 ZipOutputStream：它写出的非 ASCII 名字一定是
 *  UTF-8 并带 EFS 标志，复现不了「GBK 名、没有标志」的 1.7.2 汇文/朝华包。 */
internal class ZipFixture {
    private class Record(
        val name: String,
        val nameBytes: ByteArray,
        val data: ByteArray,
        val stored: ByteArray,
        val method: Int,
        val flags: Int,
        val crc: Long,
        val localExtra: ByteArray,
        val centralExtra: ByteArray,
        val externalAttributes: Int,
    )

    private val records = ArrayList<Record>()
    private val dataOffsets = HashMap<String, Int>()
    private val centralOffsets = HashMap<String, Int>()

    /** 尾部记录后面的归档注释。 */
    var comment: ByteArray = ByteArray(0)

    val size: Int get() = records.size

    /** 加一个文件条目。[nameEncoding] 决定名字的字节；[utf8Flag] 决定是否打 EFS 标志。
     *  局部头和中央目录里的扩展字段可以给不同的长度。 */
    fun add(
        name: String,
        data: ByteArray,
        nameEncoding: Charset = Charsets.UTF_8,
        utf8Flag: Boolean = true,
        deflated: Boolean = false,
        localExtra: ByteArray = ByteArray(0),
        centralExtra: ByteArray = localExtra,
    ) {
        val stored = if (deflated) deflate(data) else data
        records += Record(
            name = name,
            nameBytes = name.toByteArray(nameEncoding),
            data = data,
            stored = stored,
            method = if (deflated) 8 else 0,
            flags = if (utf8Flag) 0x0800 else 0,
            crc = crc32(data),
            localExtra = localExtra,
            centralExtra = centralExtra,
            externalAttributes = 0x20,
        )
    }

    fun addDirectory(name: String, nameEncoding: Charset = Charsets.UTF_8, utf8Flag: Boolean = true) {
        records += Record(
            name = name,
            nameBytes = name.toByteArray(nameEncoding),
            data = ByteArray(0),
            stored = ByteArray(0),
            method = 0,
            flags = if (utf8Flag) 0x0800 else 0,
            crc = 0,
            localExtra = ByteArray(0),
            centralExtra = ByteArray(0),
            externalAttributes = 0x10,
        )
    }

    /** 上一次 build() 里某个条目的数据起始偏移，供用例定点改坏一个字节。 */
    fun dataOffsetOf(name: String): Int = dataOffsets.getValue(name)

    /** 上一次 build() 里某个条目的中央目录记录起始偏移。记录里 +8 是通用位标志，
     *  +16 是 CRC-32，+20 是压缩后大小，+24 是压缩前大小。 */
    fun centralOffsetOf(name: String): Int = centralOffsets.getValue(name)

    fun build(): ByteArray {
        val bytes = ByteWriter()
        val localOffsets = ArrayList<Int>()
        for (record in records) {
            localOffsets += bytes.size
            bytes.u32(0x04034B50) // PK\x03\x04
            bytes.u16(20) // version needed
            bytes.u16(record.flags)
            bytes.u16(record.method)
            bytes.u16(0) // time
            bytes.u16(0x21) // date: 1980-01-01
            bytes.u32(record.crc)
            bytes.u32(record.stored.size.toLong())
            bytes.u32(record.data.size.toLong())
            bytes.u16(record.nameBytes.size)
            bytes.u16(record.localExtra.size)
            bytes.raw(record.nameBytes)
            bytes.raw(record.localExtra)
            dataOffsets[record.name] = bytes.size
            bytes.raw(record.stored)
        }
        val centralStart = bytes.size
        for ((index, record) in records.withIndex()) {
            centralOffsets[record.name] = bytes.size
            bytes.u32(0x02014B50) // PK\x01\x02
            bytes.u16(20) // version made by: DOS, 2.0
            bytes.u16(20) // version needed
            bytes.u16(record.flags)
            bytes.u16(record.method)
            bytes.u16(0)
            bytes.u16(0x21)
            bytes.u32(record.crc)
            bytes.u32(record.stored.size.toLong())
            bytes.u32(record.data.size.toLong())
            bytes.u16(record.nameBytes.size)
            bytes.u16(record.centralExtra.size)
            bytes.u16(0) // comment length
            bytes.u16(0) // disk number start
            bytes.u16(0) // internal attributes
            bytes.u32(record.externalAttributes.toLong())
            bytes.u32(localOffsets[index].toLong())
            bytes.raw(record.nameBytes)
            bytes.raw(record.centralExtra)
        }
        val centralSize = bytes.size - centralStart
        bytes.u32(0x06054B50) // PK\x05\x06
        bytes.u16(0) // this disk
        bytes.u16(0) // disk with the central directory
        bytes.u16(records.size)
        bytes.u16(records.size)
        bytes.u32(centralSize.toLong())
        bytes.u32(centralStart.toLong())
        bytes.u16(comment.size)
        bytes.raw(comment)
        return bytes.toByteArray()
    }

    private fun deflate(data: ByteArray): ByteArray {
        val deflater = Deflater(Deflater.DEFAULT_COMPRESSION, true)
        try {
            deflater.setInput(data)
            deflater.finish()
            val output = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (!deflater.finished()) {
                val count = deflater.deflate(buffer)
                output.write(buffer, 0, count)
            }
            return output.toByteArray()
        } finally {
            deflater.end()
        }
    }

    private fun crc32(data: ByteArray): Long {
        val crc = CRC32()
        crc.update(data)
        return crc.value
    }
}

/** 构造一个最小合法 sfnt：表目录 + name 表（可指定 name 表前填充多少字节，
 *  用来验证按偏移读取而不是只读文件头）。 */
internal fun buildTestFont(
    postScriptName: String,
    padBeforeNameTable: Int = 0,
    includeWindowsRecord: Boolean = true,
    nameId: Int = 6,
): ByteArray {
    val macRoman = postScriptName.toByteArray(Charsets.ISO_8859_1)
    val utf16 = postScriptName.toByteArray(Charsets.UTF_16BE)
    val records = buildList {
        if (includeWindowsRecord) add(3 to utf16) // platform 3 (Windows), UTF-16BE
        add(1 to macRoman) // platform 1 (Macintosh), Mac Roman
    }
    val recordCount = records.size
    val nameTableSize = 6 + recordCount * 12 + records.sumOf { it.second.size }
    val headerSize = 12 + 16 // sfnt header + one table record
    val nameOffset = headerSize + padBeforeNameTable
    val bytes = java.io.ByteArrayOutputStream()
    val data = java.io.DataOutputStream(bytes)
    data.writeInt(0x00010000) // sfnt version
    data.writeShort(1) // numTables
    data.writeShort(16) // searchRange
    data.writeShort(0) // entrySelector
    data.writeShort(0) // rangeShift
    data.writeInt(0x6E616D65) // 'name'
    data.writeInt(0) // checksum
    data.writeInt(nameOffset)
    data.writeInt(nameTableSize)
    repeat(padBeforeNameTable) { data.writeByte(0) }
    data.writeShort(0) // format
    data.writeShort(recordCount)
    data.writeShort(6 + recordCount * 12) // stringOffset (relative to table start)
    var stringOffset = 0
    records.forEach { (platform, raw) ->
        data.writeShort(platform)
        data.writeShort(if (platform == 3) 3 else 0) // encoding: 3 = Windows Unicode, 0 = Mac Roman
        data.writeShort(if (platform == 3) 0x409 else 0) // language
        data.writeShort(nameId) // nameID: 6 = PostScript name
        data.writeShort(raw.size)
        data.writeShort(stringOffset)
        stringOffset += raw.size
    }
    records.forEach { data.write(it.second) }
    return bytes.toByteArray()
}

/** ZIP 的多字节整数一律是小端；DataOutputStream 写的是大端，所以自己写。 */
private class ByteWriter {
    private val buffer = ByteArrayOutputStream()

    val size: Int get() = buffer.size()

    fun u16(value: Int) {
        buffer.write(value and 0xFF)
        buffer.write((value ushr 8) and 0xFF)
    }

    fun u32(value: Long) {
        repeat(4) { index -> buffer.write(((value ushr (8 * index)) and 0xFF).toInt()) }
    }

    fun raw(bytes: ByteArray) {
        buffer.write(bytes, 0, bytes.size)
    }

    fun toByteArray(): ByteArray = buffer.toByteArray()
}
