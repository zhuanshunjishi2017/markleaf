using System.Buffers.Binary;
using System.IO.Compression;
using System.Text;

namespace MarkLeaf.Services.OptionalFonts;

internal sealed class OptionalFontArchiveFormatException(string message) : IOException(message);

/// <summary>
/// 字体包 ZIP 的读取器：自己解析中央目录，按偏移取出单个条目。与 macOS 的
/// OptionalFontZipArchive、安卓的 FontPackArchive 是同一套逻辑，三端由同一批样本
/// （tests/fixtures/optional-fonts）约束着保持一致。
///
/// 不用 .NET 的 ZipArchive，是因为 1.7.2 的汇文/朝华包在中文 Windows 上打的，条目名是
/// GBK 编码且没有 UTF-8 标志（EFS）。ZipArchive 在没有指定编码时把这种名字按 UTF-8 解，
/// 解出来是替换字符，按名字对清单必然失败——旧版的「安装可选字体」就这样一个字体都没装上，
/// 却报告完成。这里按字节读名字：有标志、或本身是合法 UTF-8 的按 UTF-8，否则按 GB18030
/// （GBK 的超集）。
///
/// 只支持字体包用得到的那一部分 ZIP：单卷、非 Zip64、未加密、存储或 Deflate。整个归档的
/// SHA-256 在解析之前已经核对过（见 OptionalFontInstaller），所以这里只防越界和截断。
/// 不是线程安全的：读取要定位，一次只能有一个条目在解。
/// </summary>
internal sealed class OptionalFontZipArchive : IDisposable
{
    internal sealed class Entry(string name, long size, long compressedSize, uint crc, int method, long dataOffset)
    {
        /// <summary>解码后的条目路径；目录条目以「/」结尾。</summary>
        public string Name { get; } = name;

        /// <summary>解压后的字节数。</summary>
        public long Size { get; } = size;

        public long CompressedSize { get; } = compressedSize;

        public uint Crc { get; } = crc;

        public int Method { get; } = method;

        /// <summary>条目自己的局部头之后、压缩数据的起始偏移。</summary>
        public long DataOffset { get; } = dataOffset;

        public bool IsDirectory => Name.EndsWith('/');
    }

    private const uint LocalFileHeaderSignature = 0x04034B50; // PK\x03\x04
    private const uint CentralDirectorySignature = 0x02014B50; // PK\x01\x02
    private const uint EndOfCentralDirectorySignature = 0x06054B50; // PK\x05\x06
    private const int LocalFileHeaderBytes = 30;
    private const int CentralDirectoryHeaderBytes = 46;
    private const int EndOfCentralDirectoryBytes = 22;
    private const int MaxCommentBytes = 0xFFFF;
    private const ushort UnsignedMax16 = 0xFFFF;
    private const uint UnsignedMax32 = 0xFFFFFFFF;

    /// <summary>通用位标志：bit 0 加密，bit 11 名字是 UTF-8（EFS）。</summary>
    private const int FlagEncrypted = 0x0001;
    private const int FlagUtf8 = 0x0800;

    private const int MethodStored = 0;
    private const int MethodDeflated = 8;
    private const int BufferBytes = 256 * 1024;

    private static readonly Encoding Utf8Strict = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    // GB18030 在 .NET 里由 System.Text.Encoding.CodePages 提供，要先登记才取得到；
    // 解码失败必须抛出来，所以两边都用抛异常的回退。
    private static readonly Encoding? Gb18030 = CreateGb18030();

    private readonly Stream _input;

    /// <summary>中央目录里的全部条目（含目录条目），按归档内的顺序。</summary>
    public IReadOnlyList<Entry> Entries { get; }

    public OptionalFontZipArchive(string path)
        : this(new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 64 * 1024, FileOptions.RandomAccess))
    {
    }

    public OptionalFontZipArchive(Stream stream)
    {
        _input = stream;
        try
        {
            Entries = ReadCentralDirectory();
        }
        catch
        {
            // 构造失败就没有人来 Dispose：先把句柄放掉再抛
            _input.Dispose();
            throw;
        }
    }

    public Entry? FindEntry(string path) => Entries.FirstOrDefault(candidate => candidate.Name == path);

    /// <summary>取出条目的内容。压缩数据从头读到尾必须正好是 CompressedSize 个字节，
    /// 解出来正好 Size 个字节、CRC-32 相符，任何一处不对都抛异常。</summary>
    public void Extract(Entry entry, Stream output)
    {
        if (entry.IsDirectory)
        {
            throw Malformed($"cannot extract a directory entry: {entry.Name}");
        }
        _input.Position = entry.DataOffset;
        var crc = new Crc32();
        long written = 0;
        var remaining = entry.CompressedSize;
        var buffer = new byte[BufferBytes];
        try
        {
            switch (entry.Method)
            {
                case MethodStored:
                    while (remaining > 0)
                    {
                        var count = ReadChunk(buffer, remaining);
                        output.Write(buffer, 0, count);
                        crc.Update(buffer.AsSpan(0, count));
                        written += count;
                        remaining -= count;
                    }
                    break;
                case MethodDeflated:
                    {
                        // 只让它读到条目声明的长度为止：后面的字节属于别的结构
                        using var limited = new LimitedStream(_input, remaining);
                        using var deflate = new DeflateStream(limited, CompressionMode.Decompress);
                        int produced;
                        while ((produced = deflate.Read(buffer, 0, buffer.Length)) > 0)
                        {
                            output.Write(buffer, 0, produced);
                            crc.Update(buffer.AsSpan(0, produced));
                            written += produced;
                            if (written > entry.Size)
                            {
                                throw Malformed($"{entry.Name}: inflated data is larger than the directory says");
                            }
                        }
                        remaining -= limited.Consumed;
                        if (remaining != 0)
                        {
                            throw Malformed($"deflate data in {entry.Name} ended before its declared size");
                        }
                        break;
                    }
                default:
                    throw Malformed($"unsupported compression method {entry.Method} in {entry.Name}");
            }
        }
        catch (Exception exception) when (exception is not OptionalFontArchiveFormatException && exception is not IOException)
        {
            // DeflateStream 对坏数据抛的是 InvalidDataException 一类，统一成归档格式错误
            throw Malformed($"deflate data in {entry.Name} is corrupt or truncated: {exception.GetType().Name}");
        }
        if (written != entry.Size || crc.Value != entry.Crc)
        {
            throw Malformed($"{entry.Name}: size or CRC-32 does not match the directory");
        }
    }

    /// <summary>取出条目的全部内容。只用于许可证这类小文件。</summary>
    public byte[] ExtractToArray(Entry entry)
    {
        using var output = new MemoryStream();
        Extract(entry, output);
        return output.ToArray();
    }

    public void Dispose() => _input.Dispose();

    // ---- 中央目录 ----

    private List<Entry> ReadCentralDirectory()
    {
        var length = _input.Length;
        var endRecord = FindEndOfCentralDirectory();
        if (ReadUInt16(endRecord + 4) != 0 || ReadUInt16(endRecord + 6) != 0)
        {
            throw Malformed("multi-volume archives are not supported");
        }
        var count = ReadUInt16(endRecord + 10);
        var directorySize = ReadUInt32(endRecord + 12);
        var directoryOffset = ReadUInt32(endRecord + 16);
        if (count == UnsignedMax16 || directorySize == UnsignedMax32 || directoryOffset == UnsignedMax32)
        {
            throw Malformed("Zip64 archives are not supported");
        }
        if ((long)directoryOffset + directorySize > endRecord)
        {
            throw Malformed("central directory lies outside the archive");
        }

        var directory = ReadBytes(directoryOffset, (int)directorySize);
        var entries = new List<Entry>(count);
        var position = 0;
        for (var index = 0; index < count; index++)
        {
            if (position + CentralDirectoryHeaderBytes > directory.Length)
            {
                throw Malformed("central directory is truncated");
            }
            if (BinaryPrimitives.ReadUInt32LittleEndian(directory.AsSpan(position)) != CentralDirectorySignature)
            {
                throw Malformed("bad central directory entry");
            }
            var flags = BinaryPrimitives.ReadUInt16LittleEndian(directory.AsSpan(position + 8));
            var method = BinaryPrimitives.ReadUInt16LittleEndian(directory.AsSpan(position + 10));
            var crc = BinaryPrimitives.ReadUInt32LittleEndian(directory.AsSpan(position + 16));
            var compressedSize = BinaryPrimitives.ReadUInt32LittleEndian(directory.AsSpan(position + 20));
            var size = BinaryPrimitives.ReadUInt32LittleEndian(directory.AsSpan(position + 24));
            var nameLength = BinaryPrimitives.ReadUInt16LittleEndian(directory.AsSpan(position + 28));
            var extraLength = BinaryPrimitives.ReadUInt16LittleEndian(directory.AsSpan(position + 30));
            var commentLength = BinaryPrimitives.ReadUInt16LittleEndian(directory.AsSpan(position + 32));
            var localHeaderOffset = BinaryPrimitives.ReadUInt32LittleEndian(directory.AsSpan(position + 42));
            var recordEnd = position + CentralDirectoryHeaderBytes + nameLength + extraLength + commentLength;
            if (recordEnd > directory.Length)
            {
                throw Malformed("central directory is truncated");
            }
            if ((flags & FlagEncrypted) != 0)
            {
                throw Malformed("encrypted entries are not supported");
            }
            if (compressedSize == UnsignedMax32 || size == UnsignedMax32 || localHeaderOffset == UnsignedMax32)
            {
                throw Malformed("Zip64 archives are not supported");
            }
            var name = DecodeEntryName(
                directory.AsSpan(position + CentralDirectoryHeaderBytes, nameLength),
                (flags & FlagUtf8) != 0);
            if (name.Length == 0)
            {
                throw Malformed("empty entry name");
            }
            // 数据紧跟在条目自己的局部头后面；局部头里的名字长度、扩展字段长度可以和
            // 中央目录里的不同（汇文/朝华包两处的扩展字段就不一样长），必须单独读
            var dataOffset = LocalDataOffset(localHeaderOffset);
            if (dataOffset + compressedSize > length)
            {
                throw Malformed("entry data lies outside the archive");
            }
            entries.Add(new Entry(name, size, compressedSize, crc, method, dataOffset));
            position = recordEnd;
        }
        if (position != directory.Length)
        {
            throw Malformed("central directory size does not match its entries");
        }
        return entries;
    }

    /// <summary>尾部记录（PK\x05\x06）后面可以跟一段注释，注释里也可能出现同样的签名。
    /// 所以从后往前找，取「后面正好剩下注释长度所指字节数」的那一个。</summary>
    private long FindEndOfCentralDirectory()
    {
        var length = _input.Length;
        var tailStart = Math.Max(0L, length - MaxCommentBytes - EndOfCentralDirectoryBytes);
        var tail = ReadBytes(tailStart, (int)(length - tailStart));
        var index = tail.Length - EndOfCentralDirectoryBytes;
        while (index >= 0)
        {
            if (BinaryPrimitives.ReadUInt32LittleEndian(tail.AsSpan(index)) == EndOfCentralDirectorySignature
                && BinaryPrimitives.ReadUInt16LittleEndian(tail.AsSpan(index + 20)) == tail.Length - index - EndOfCentralDirectoryBytes)
            {
                return tailStart + index;
            }
            index--;
        }
        throw Malformed("no end of central directory record");
    }

    private long LocalDataOffset(long localHeaderOffset)
    {
        if (ReadUInt32(localHeaderOffset) != LocalFileHeaderSignature)
        {
            throw Malformed("bad local file header");
        }
        return localHeaderOffset + LocalFileHeaderBytes
            + ReadUInt16(localHeaderOffset + 26) + ReadUInt16(localHeaderOffset + 28);
    }

    private static string DecodeEntryName(ReadOnlySpan<byte> raw, bool utf8Flagged)
    {
        try
        {
            return Utf8Strict.GetString(raw);
        }
        catch (DecoderFallbackException)
        {
            // 带 UTF-8 标志的名字必须是 UTF-8；没有标志的可以是别的编码，交给下面按 GB18030 试
            if (utf8Flagged)
            {
                throw Malformed("entry name flagged UTF-8 is not valid UTF-8");
            }
        }
        if (Gb18030 is null)
        {
            throw Malformed("GB18030 encoding is unavailable");
        }
        try
        {
            return Gb18030.GetString(raw);
        }
        catch (DecoderFallbackException)
        {
            throw Malformed("entry name is neither UTF-8 nor GB18030");
        }
    }

    private static Encoding? CreateGb18030()
    {
        try
        {
            Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
            return Encoding.GetEncoding(
                "GB18030",
                EncoderFallback.ExceptionFallback,
                DecoderFallback.ExceptionFallback);
        }
        catch (ArgumentException)
        {
            return null;
        }
    }

    /// <summary>从归档的当前偏移读最多 [remaining] 个字节；在声明的大小之前就到头了就抛异常。</summary>
    private int ReadChunk(byte[] buffer, long remaining)
    {
        if (remaining <= 0)
        {
            throw Malformed("entry data is shorter than the directory says");
        }
        var count = _input.Read(buffer, 0, (int)Math.Min(buffer.Length, remaining));
        if (count <= 0)
        {
            throw Malformed("archive is shorter than the directory says");
        }
        return count;
    }

    private ushort ReadUInt16(long at)
    {
        if (at < 0 || at + 2 > _input.Length)
        {
            throw Malformed("record lies outside the archive");
        }
        _input.Position = at;
        Span<byte> bytes = stackalloc byte[2];
        _input.ReadExactly(bytes);
        return BinaryPrimitives.ReadUInt16LittleEndian(bytes);
    }

    private uint ReadUInt32(long at)
    {
        if (at < 0 || at + 4 > _input.Length)
        {
            throw Malformed("record lies outside the archive");
        }
        _input.Position = at;
        Span<byte> bytes = stackalloc byte[4];
        _input.ReadExactly(bytes);
        return BinaryPrimitives.ReadUInt32LittleEndian(bytes);
    }

    private byte[] ReadBytes(long at, int length)
    {
        if (at < 0 || length < 0 || at + length > _input.Length)
        {
            throw Malformed("record lies outside the archive");
        }
        var bytes = new byte[length];
        _input.Position = at;
        _input.ReadExactly(bytes);
        return bytes;
    }

    private static OptionalFontArchiveFormatException Malformed(string message) => new(message);

    /// <summary>只许从底层流读出 [limit] 个字节的只读视图；Consumed 记它实际读了多少。</summary>
    private sealed class LimitedStream : Stream
    {
        private readonly Stream _inner;
        private long _remaining;
        private long _consumed;

        public LimitedStream(Stream inner, long limit)
        {
            _inner = inner;
            _remaining = limit;
        }

        public long Consumed => _consumed;

        public override bool CanRead => true;
        public override bool CanSeek => false;
        public override bool CanWrite => false;
        public override long Length => throw new NotSupportedException();
        public override long Position { get => throw new NotSupportedException(); set => throw new NotSupportedException(); }

        public override int Read(byte[] buffer, int offset, int count) => Read(buffer.AsSpan(offset, count));

        public override int Read(Span<byte> buffer)
        {
            var allowed = (int)Math.Min(buffer.Length, _remaining);
            if (allowed == 0)
            {
                return 0;
            }
            var read = _inner.Read(buffer[..allowed]);
            _remaining -= read;
            _consumed += read;
            return read;
        }

        public override void Flush() { }
        public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] buffer, int offset, int count) => throw new NotSupportedException();
    }

    /// <summary>ZIP 用的 CRC-32（IEEE 802.3，反射多项式）。</summary>
    private struct Crc32
    {
        private static readonly uint[] Table = BuildTable();

        private uint _value;

        public Crc32() => _value = 0xFFFFFFFF;

        public readonly uint Value => _value ^ 0xFFFFFFFF;

        public void Update(ReadOnlySpan<byte> bytes)
        {
            foreach (var octet in bytes)
            {
                _value = Table[(_value ^ octet) & 0xFF] ^ (_value >> 8);
            }
        }

        private static uint[] BuildTable()
        {
            var table = new uint[256];
            for (uint index = 0; index < table.Length; index++)
            {
                var value = index;
                for (var bit = 0; bit < 8; bit++)
                {
                    value = (value & 1) == 1 ? 0xEDB88320 ^ (value >> 1) : value >> 1;
                }
                table[index] = value;
            }
            return table;
        }
    }
}
