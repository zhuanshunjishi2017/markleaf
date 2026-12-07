using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using MarkLeaf.Services.OptionalFonts;

namespace MarkLeaf.Tests;

/// <summary>
/// 可选字体测试的公共部分：找到三端共用的样本（tests/fixtures/optional-fonts，随测试项目
/// 复制到输出目录的 OptionalFonts 下）、一个手写的 ZIP 拼装器、一个只动临时目录的假字体系统。
/// </summary>
internal static class OptionalFontTestSupport
{
    public static string Fixtures => Path.Combine(AppContext.BaseDirectory, "OptionalFonts");

    public static JsonDocument LoadJson(string name) => JsonDocument.Parse(File.ReadAllBytes(Path.Combine(Fixtures, name)));

    public static byte[] Font(string fileName) => File.ReadAllBytes(Path.Combine(Fixtures, "fonts", fileName));

    /// <summary>JSON 里的字符串或字符串数组；null 或缺省时是空列表。</summary>
    public static List<string> Strings(JsonElement element, string property)
    {
        if (!element.TryGetProperty(property, out var value) || value.ValueKind == JsonValueKind.Null)
        {
            return [];
        }
        return value.ValueKind == JsonValueKind.Array
            ? value.EnumerateArray().Select(item => item.GetString()!).ToList()
            : [value.GetString()!];
    }

    public static string Sha256(byte[] bytes) => Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();

    public static string Sha256(Stream stream) => Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();

    public sealed record ZipEntrySpec(byte[] NameBytes, byte[] Data, bool Utf8Flag = true, uint? Crc = null);

    /// <summary>手写的 ZIP：全部存储（不压缩），条目名给的是字节，可以复现「GBK 名、没有标志」的包。</summary>
    public static byte[] BuildZip(params ZipEntrySpec[] entries)
    {
        var output = new MemoryStream();
        var writer = new BinaryWriter(output, Encoding.UTF8, leaveOpen: true);
        var localOffsets = new List<int>();
        foreach (var entry in entries)
        {
            localOffsets.Add((int)output.Position);
            var crc = entry.Crc ?? Crc32(entry.Data);
            writer.Write(0x04034B50u); // PK\x03\x04
            writer.Write((ushort)20);
            writer.Write((ushort)(entry.Utf8Flag ? 0x0800 : 0));
            writer.Write((ushort)0); // stored
            writer.Write((ushort)0);
            writer.Write((ushort)0x21);
            writer.Write(crc);
            writer.Write((uint)entry.Data.Length);
            writer.Write((uint)entry.Data.Length);
            writer.Write((ushort)entry.NameBytes.Length);
            writer.Write((ushort)0);
            writer.Write(entry.NameBytes);
            writer.Write(entry.Data);
        }
        var centralStart = (int)output.Position;
        for (var index = 0; index < entries.Length; index++)
        {
            var entry = entries[index];
            var crc = entry.Crc ?? Crc32(entry.Data);
            writer.Write(0x02014B50u); // PK\x01\x02
            writer.Write((ushort)0x001F); // version made by: MS-DOS 3.1
            writer.Write((ushort)20);
            writer.Write((ushort)(entry.Utf8Flag ? 0x0800 : 0));
            writer.Write((ushort)0);
            writer.Write((ushort)0);
            writer.Write((ushort)0x21);
            writer.Write(crc);
            writer.Write((uint)entry.Data.Length);
            writer.Write((uint)entry.Data.Length);
            writer.Write((ushort)entry.NameBytes.Length);
            writer.Write((ushort)0);
            writer.Write((ushort)0);
            writer.Write((ushort)0);
            writer.Write((ushort)0);
            writer.Write(0x20u);
            writer.Write((uint)localOffsets[index]);
            writer.Write(entry.NameBytes);
        }
        var centralSize = (int)output.Position - centralStart;
        writer.Write(0x06054B50u); // PK\x05\x06
        writer.Write((ushort)0);
        writer.Write((ushort)0);
        writer.Write((ushort)entries.Length);
        writer.Write((ushort)entries.Length);
        writer.Write((uint)centralSize);
        writer.Write((uint)centralStart);
        writer.Write((ushort)0);
        writer.Flush();
        return output.ToArray();
    }

    private static uint Crc32(byte[] data)
    {
        uint value = 0xFFFFFFFF;
        foreach (var octet in data)
        {
            value ^= octet;
            for (var bit = 0; bit < 8; bit++)
            {
                value = (value & 1) == 1 ? 0xEDB88320 ^ (value >> 1) : value >> 1;
            }
        }
        return value ^ 0xFFFFFFFF;
    }

    /// <summary>用例用的字体包：alpha.ttf 的 PostScript 名称是 AlphaTest，beta.otf 是 CffName。</summary>
    public static OptionalFontPack VectorPack(byte[] zipBytes, string? licenseFileName = "LICENSE.txt") => new(
        "vector",
        "vector",
        "Vector Pack",
        "vector.zip",
        Sha256(zipBytes),
        new OptionalFontLicense("Vector License", "https://example.invalid/vector-license", licenseFileName),
        [
            new OptionalFontFile("Alpha", "alpha.ttf", ["AlphaTest"]),
            new OptionalFontFile("Beta", "beta.otf", ["CffName"]),
        ]);

    public static OptionalFontPack Pack(byte[] zipBytes, string sha256) => VectorPack(zipBytes) with { Sha256 = sha256 };

    /// <summary>归档里就是这两个字体（加可选的许可证文件，或一个多出来的条目）。</summary>
    public static byte[] PackZip(byte[]? alpha = null, byte[]? beta = null, bool withLicense = true, string extraEntry = "")
    {
        var specs = new List<ZipEntrySpec>
        {
            new(Encoding.UTF8.GetBytes("alpha.ttf"), alpha ?? Font("windows-and-macintosh-records.ttf")),
            new(Encoding.UTF8.GetBytes("beta.otf"), beta ?? Font("cff-open-type.otf")),
        };
        if (withLicense)
        {
            specs.Add(new ZipEntrySpec(Encoding.UTF8.GetBytes("LICENSE.txt"), Encoding.UTF8.GetBytes("Vector License text\n")));
        }
        if (extraEntry.Length > 0)
        {
            specs.Add(new ZipEntrySpec(Encoding.UTF8.GetBytes(extraEntry), [1, 2, 3]));
        }
        return BuildZip(specs.ToArray());
    }

    /// <summary>只动临时目录的字体系统：登记表和文件都是内存加临时文件，不碰真的注册表。</summary>
    internal sealed class FakeFontSystem : IOptionalFontSystem
    {
        public FakeFontSystem()
        {
            Root = Path.Combine(Path.GetTempPath(), "MarkLeafTests", "optional-fonts", Guid.NewGuid().ToString("N"));
        }

        public string Root { get; }

        /// <summary>已登记的字体文件路径（相当于 HKCU 的字体登记）。</summary>
        public HashSet<string> Registered { get; } = new(StringComparer.OrdinalIgnoreCase);

        /// <summary>系统字体目录里原有的文件名：谁装的不知道，MarkLeaf 不该动它们。</summary>
        public HashSet<string> External { get; } = new(StringComparer.OrdinalIgnoreCase);

        /// <summary>正被占用、删不掉的文件。</summary>
        public HashSet<string> Locked { get; } = new(StringComparer.OrdinalIgnoreCase);

        /// <summary>返回 true 的路径登记会失败。</summary>
        public Func<string, bool>? FailRegistration { get; set; }

        public int Notifications { get; private set; }

        public string UserFontPath(string fileName) => Path.Combine(Root, "user", fileName);

        public string? FindInstalledFontPath(string fileName) =>
            External.Contains(fileName)
                ? Path.Combine(Root, "system", fileName)
                : Registered.Contains(UserFontPath(fileName))
                    ? UserFontPath(fileName)
                    : null;

        public void InstallFontFile(string stagedFile, string target)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            File.Copy(stagedFile, target);
        }

        public bool FontFileExists(string path) => File.Exists(path);

        public void RegisterFont(string path)
        {
            if (FailRegistration?.Invoke(path) == true)
            {
                throw new OptionalFontInstallException(OptionalFontErrorKind.RegistrationFailed, "injected failure");
            }
            Registered.Add(path);
        }

        public void UnregisterFont(string path) => Registered.Remove(path);

        public void DeleteFontFile(string path)
        {
            if (Locked.Contains(path) && File.Exists(path))
            {
                throw new IOException("the font is in use");
            }
            File.Delete(path);
        }

        public void NotifyFontsChanged() => Notifications++;

        public void DeleteAll()
        {
            try
            {
                Directory.Delete(Root, recursive: true);
            }
            catch (IOException)
            {
                // 临时目录删不掉不影响测试结论
            }
        }
    }

    /// <summary>直接回放给定响应的 HttpClient 管道。</summary>
    internal sealed class FakeHandler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(respond(request));
    }

    /// <summary>请求一直挂着，直到被取消。</summary>
    internal sealed class HangingHandler : HttpMessageHandler
    {
        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            await Task.Delay(Timeout.Infinite, cancellationToken);
            throw new InvalidOperationException("unreachable");
        }
    }
}
