namespace MarkLeaf.Services.OptionalFonts;

/// <summary>字体包里的一个字体文件。FileName 既是它在包里的条目名，也是安装到本机后的文件名。</summary>
internal sealed record OptionalFontFile(string DisplayName, string FileName, string[] PostScriptNames);

/// <summary>许可证。FileName 是字体包里随附的许可证文件的名字，安装时随字体一起解出来；
/// 为 null 表示包里没有许可证文件（1.7.2 的汇文/朝华包就是），条款只以 Url 指向的作者授权页为准。</summary>
internal sealed record OptionalFontLicense(string Name, string Url, string? FileName);

internal sealed record OptionalFontPack(
    string Id,
    string StyleId,
    string DisplayName,
    string AssetName,
    string Sha256,
    OptionalFontLicense? License,
    IReadOnlyList<OptionalFontFile> Files,
    string? UnavailableReason = null)
{
    /// <summary>安装的依据是「有许可证名、有条款出处」；包里是否随附许可证文件不影响。</summary>
    public bool IsInstallable => UnavailableReason is null && License is not null && Files.Count > 0;
}

/// <summary>归档条目校验的结果：字体文件名 → 归档内路径；许可证文件的归档内路径
/// （字体包没有随附许可证文件时为 null）。</summary>
internal sealed record ValidatedOptionalFontArchive(
    IReadOnlyDictionary<string, string> FontEntries,
    string? LicenseEntry);

internal enum OptionalFontArchiveErrorKind
{
    Unavailable,
    UnsafeEntry,
    UnexpectedFont,
    DuplicateFont,
    MissingFonts,
    MissingLicense,
    DuplicateLicense,
}

/// <summary>归档的条目清单与字体包对不上。Kind 和 Arguments 带着出错的对象，
/// 三端共用的测试拿它们和样本逐项比对。</summary>
internal sealed class OptionalFontArchiveException(OptionalFontArchiveErrorKind kind, IReadOnlyList<string> arguments)
    : Exception(Describe(kind, arguments))
{
    public OptionalFontArchiveErrorKind Kind { get; } = kind;

    public IReadOnlyList<string> Arguments { get; } = arguments;

    private static string Describe(OptionalFontArchiveErrorKind kind, IReadOnlyList<string> arguments) => kind switch
    {
        OptionalFontArchiveErrorKind.Unavailable => $"pack not installable: {arguments[0]}",
        OptionalFontArchiveErrorKind.UnsafeEntry => $"unsafe archive entry: {arguments[0]}",
        OptionalFontArchiveErrorKind.UnexpectedFont => $"unexpected font file: {arguments[0]}",
        OptionalFontArchiveErrorKind.DuplicateFont => $"duplicate font file: {arguments[0]}",
        OptionalFontArchiveErrorKind.MissingFonts => $"missing font files: [{string.Join(", ", arguments)}]",
        OptionalFontArchiveErrorKind.MissingLicense => $"missing license file: {arguments[0]}",
        OptionalFontArchiveErrorKind.DuplicateLicense => $"duplicate license file: {arguments[0]}",
        _ => kind.ToString(),
    };
}

/// <summary>
/// 可选字体包的清单与校验规则。ReleaseTag 和 Packs 在 OptionalFontCatalog.Generated.cs 里，
/// 由三端共用的 packages/optional-fonts/catalog.json 生成——macOS 和安卓读的是同一份清单，
/// 所以字体包不要手写在这里。
/// </summary>
internal static partial class OptionalFontCatalog
{
    public static Uri AssetUri(OptionalFontPack pack) => new(
        $"https://github.com/zhuanshunjishi2017/markleaf/releases/download/{ReleaseTag}/{Uri.EscapeDataString(pack.AssetName)}");

    public static bool ValidatesSha256(string actual, OptionalFontPack pack) =>
        string.Equals(actual, pack.Sha256, StringComparison.OrdinalIgnoreCase);

    /// <summary>
    /// 校验归档的条目清单（与 macOS、安卓同一规则）：路径不得逃逸；字体文件名须与清单完全一致
    /// （多、少、重名都拒绝）；清单声明了许可证文件的，归档里必须有且只有一个；没有声明的
    /// （汇文/朝华）不要求，归档里即使有别的说明文件也只当普通文件忽略。
    /// </summary>
    public static ValidatedOptionalFontArchive ValidatedArchiveEntries(
        IReadOnlyList<string> archiveEntries,
        OptionalFontPack pack)
    {
        if (!pack.IsInstallable)
        {
            throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.Unavailable, [pack.Id]);
        }
        var expectedLicense = pack.License?.FileName;
        var expected = pack.Files.Select(file => file.FileName).ToHashSet(StringComparer.Ordinal);
        var matched = new Dictionary<string, string>(StringComparer.Ordinal);
        string? licenseEntry = null;

        foreach (var rawEntry in archiveEntries)
        {
            ValidateArchivePath(rawEntry);
            if (rawEntry.EndsWith('/'))
            {
                continue;
            }
            var fileName = rawEntry[(rawEntry.LastIndexOf('/') + 1)..];
            if (fileName == expectedLicense)
            {
                if (licenseEntry is not null)
                {
                    throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.DuplicateLicense, [expectedLicense!]);
                }
                licenseEntry = rawEntry;
                continue;
            }
            var extension = Path.GetExtension(fileName).ToLowerInvariant();
            if (extension is not (".ttf" or ".otf" or ".ttc" or ".otc"))
            {
                continue;
            }
            if (!expected.Contains(fileName))
            {
                throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.UnexpectedFont, [fileName]);
            }
            if (matched.ContainsKey(fileName))
            {
                throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.DuplicateFont, [fileName]);
            }
            matched[fileName] = rawEntry;
        }

        var missing = expected
            .Where(fileName => !matched.ContainsKey(fileName))
            .OrderBy(fileName => fileName, StringComparer.Ordinal)
            .ToList();
        if (missing.Count > 0)
        {
            throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.MissingFonts, missing);
        }
        // 声明了随附许可证文件的，归档里必须有且只有一个；没有声明的（汇文/朝华）不要求
        if (licenseEntry is null && expectedLicense is not null)
        {
            throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.MissingLicense, [expectedLicense!]);
        }
        return new ValidatedOptionalFontArchive(matched, licenseEntry);
    }

    private static void ValidateArchivePath(string entry)
    {
        var components = entry.Split('/');
        var hasUnsafeComponent = components.Any(part => part == ".." || part == ".");
        if (entry.Length == 0
            || entry.Contains('\\')
            || entry.Contains(':')
            || entry.StartsWith('/')
            || entry.Contains('\0')
            || hasUnsafeComponent)
        {
            throw new OptionalFontArchiveException(OptionalFontArchiveErrorKind.UnsafeEntry, [entry]);
        }
    }
}
