using System.Text;

namespace MarkLeaf.Services.OptionalFonts;

/// <summary>
/// 从 TrueType / OpenType 字体文件里读 PostScript 名称（name 表的 nameID 6）。安装前与清单
/// 逐个比对，对齐 macOS OptionalFontInstaller 的 PostScript 校验。与安卓的 FontNameReader
/// 是同一套逻辑，共用 tests/fixtures/optional-fonts 里的字体样本。
///
/// 只解析 sfnt 头与 name 表，不依赖任何字体库。按表目录给出的偏移读取，
/// 不把整个字体文件读进内存。
/// </summary>
internal static class FontNameReader
{
    private const uint NameTableTag = 0x6E616D65; // 'name'
    private const uint TrueType = 0x00010000;
    private const uint OpenType = 0x4F54544F; // 'OTTO'
    private const int PostScriptNameId = 6;

    /// <summary>字体的 PostScript 名称；文件不是 sfnt、没有 name 表或没有 nameID 6 时为 null。</summary>
    public static string? PostScriptName(string path)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 4 * 1024, FileOptions.RandomAccess);
            return PostScriptName(stream);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    public static string? PostScriptName(Stream file)
    {
        var length = file.Length;
        if (length < 12)
        {
            return null;
        }
        var sfntVersion = ReadUInt32(file, 0);
        if (sfntVersion != TrueType && sfntVersion != OpenType)
        {
            return null;
        }
        var tableCount = ReadUInt16(file, 4);
        long nameTableOffset = -1;
        for (var index = 0; index < tableCount; index++)
        {
            var record = 12L + index * 16;
            if (record + 16 > length)
            {
                return null;
            }
            if (ReadUInt32(file, record) == NameTableTag)
            {
                nameTableOffset = ReadUInt32(file, record + 8);
                break;
            }
        }
        if (nameTableOffset < 0 || nameTableOffset + 6 > length)
        {
            return null;
        }
        var count = ReadUInt16(file, nameTableOffset + 2);
        var stringOffset = nameTableOffset + ReadUInt16(file, nameTableOffset + 4);
        string? fallback = null;
        for (var index = 0; index < count; index++)
        {
            var record = nameTableOffset + 6 + index * 12;
            if (record + 12 > length)
            {
                return null;
            }
            var platformId = ReadUInt16(file, record);
            if (ReadUInt16(file, record + 6) != PostScriptNameId)
            {
                continue;
            }
            var stringLength = ReadUInt16(file, record + 8);
            var offset = stringOffset + ReadUInt16(file, record + 10);
            if (offset + stringLength > length)
            {
                continue;
            }
            var raw = ReadBytes(file, offset, (int)stringLength);
            var decoded = platformId is 3 or 0 ? Utf16BigEndian(raw) : Latin1(raw);
            // 优先 Windows 记录；只有 Macintosh 记录时用 Mac Roman 的 ASCII 子集
            if (platformId == 3)
            {
                return decoded;
            }
            fallback ??= decoded;
        }
        return fallback;
    }

    private static string Utf16BigEndian(byte[] raw)
    {
        var characters = new char[raw.Length / 2];
        for (var index = 0; index < characters.Length; index++)
        {
            characters[index] = (char)((raw[index * 2] << 8) | raw[index * 2 + 1]);
        }
        return new string(characters);
    }

    private static string Latin1(byte[] raw) => Encoding.Latin1.GetString(raw);

    /// <summary>越界时返回 -1：损坏的字体只应该读不出名称，不应该把调用方带崩。</summary>
    private static long ReadUInt16(Stream file, long offset)
    {
        if (offset < 0 || offset + 2 > file.Length)
        {
            return -1;
        }
        Span<byte> bytes = stackalloc byte[2];
        file.Position = offset;
        file.ReadExactly(bytes);
        return (ushort)((bytes[0] << 8) | bytes[1]);
    }

    private static long ReadUInt32(Stream file, long offset)
    {
        if (offset < 0 || offset + 4 > file.Length)
        {
            return -1;
        }
        Span<byte> bytes = stackalloc byte[4];
        file.Position = offset;
        file.ReadExactly(bytes);
        return (uint)((bytes[0] << 24) | (bytes[1] << 16) | (bytes[2] << 8) | bytes[3]);
    }

    private static byte[] ReadBytes(Stream file, long offset, int length)
    {
        var bytes = new byte[length];
        file.Position = offset;
        file.ReadExactly(bytes);
        return bytes;
    }
}
