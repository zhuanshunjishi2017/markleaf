package com.markleaf.app.fonts

import java.io.File
import java.io.RandomAccessFile

/** 从 TrueType / OpenType 字体文件里读 PostScript 名称（name 表的 nameID 6）。
 *  安装前与清单逐个比对（对齐桌面 OptionalFontInstaller 的 PostScript 校验）。
 *
 *  只解析 sfnt 头与 name 表，不依赖任何字体库。按表目录给出的偏移读取，
 *  不把整个字体文件读进内存。 */
internal object FontNameReader {
    private const val NAME_TABLE_TAG = 0x6E616D65L // 'name'
    private const val TRUE_TYPE = 0x00010000L
    private const val OPEN_TYPE = 0x4F54544FL // 'OTTO'

    /** 字体的 PostScript 名称；文件不是 sfnt、没有 name 表或没有 nameID 6 时返回 null。 */
    fun postScriptName(file: File): String? = try {
        RandomAccessFile(file, "r").use { randomAccessFile -> postScriptName(randomAccessFile) }
    } catch (exception: Exception) {
        null
    }

    private fun postScriptName(file: RandomAccessFile): String? {
        if (file.length() < 12) return null
        val sfntVersion = file.readU32(0)
        if (sfntVersion != TRUE_TYPE && sfntVersion != OPEN_TYPE) return null
        val tableCount = file.readU16(4)
        var nameTableOffset = -1L
        for (i in 0 until tableCount) {
            val record = 12L + i * 16
            if (record + 16 > file.length()) return null
            if (file.readU32(record) == NAME_TABLE_TAG) {
                nameTableOffset = file.readU32(record + 8)
                break
            }
        }
        if (nameTableOffset < 0 || nameTableOffset + 6 > file.length()) return null
        val count = file.readU16(nameTableOffset + 2)
        val stringOffset = nameTableOffset + file.readU16(nameTableOffset + 4)
        var fallback: String? = null
        for (i in 0 until count) {
            val record = nameTableOffset + 6L + i * 12
            if (record + 12 > file.length()) return null
            val platformId = file.readU16(record)
            if (file.readU16(record + 6) != POSTSCRIPT_NAME_ID) continue
            val length = file.readU16(record + 8)
            val offset = stringOffset + file.readU16(record + 10)
            if (offset + length > file.length()) continue
            val raw = file.readBytes(offset, length)
            val decoded = if (platformId == 3L || platformId == 0L) utf16Be(raw) else String(raw, Charsets.ISO_8859_1)
            // 优先 Windows 记录；只有 Macintosh 记录时用 Mac Roman 的 ASCII 子集
            if (platformId == 3L) return decoded
            if (fallback == null) fallback = decoded
        }
        return fallback
    }

    private const val POSTSCRIPT_NAME_ID = 6L

    private fun utf16Be(raw: ByteArray): String {
        val chars = CharArray(raw.size / 2)
        for (i in chars.indices) {
            chars[i] = ((raw[i * 2].toInt() and 0xFF) shl 8 or (raw[i * 2 + 1].toInt() and 0xFF)).toChar()
        }
        return String(chars)
    }

    private fun RandomAccessFile.readU16(offset: Long): Long {
        if (offset < 0 || offset + 2 > length()) return -1
        seek(offset)
        return (readUnsignedByte().toLong() shl 8) or readUnsignedByte().toLong()
    }

    private fun RandomAccessFile.readU32(offset: Long): Long {
        if (offset < 0 || offset + 4 > length()) return -1
        seek(offset)
        var value = 0L
        repeat(4) { value = (value shl 8) or readUnsignedByte().toLong() }
        return value
    }

    private fun RandomAccessFile.readBytes(offset: Long, length: Long): ByteArray {
        val buffer = ByteArray(length.toInt())
        seek(offset)
        readFully(buffer)
        return buffer
    }
}
