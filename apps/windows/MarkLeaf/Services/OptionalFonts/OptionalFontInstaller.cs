using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json;
using MarkLeaf.App;
using MarkLeaf.Native;
using Microsoft.Win32;

namespace MarkLeaf.Services.OptionalFonts;

internal enum OptionalFontPackStatusKind
{
    Unavailable,
    InstalledByMarkLeaf,
    InstalledExternally,
    Partial,
    Missing,
}

internal readonly record struct OptionalFontPackStatus(OptionalFontPackStatusKind Kind, string? Reason = null);

/// <summary>某个状态下能做什么，与 macOS OptionalFontPresentation.actions 同一张表。</summary>
internal readonly record struct OptionalFontActionState(bool CanInstall, bool CanUninstall, bool CanOpenLicense)
{
    public static OptionalFontActionState For(OptionalFontPack pack, OptionalFontPackStatus status)
    {
        var canOpenLicense = pack.License is not null;
        return status.Kind switch
        {
            OptionalFontPackStatusKind.Missing => new OptionalFontActionState(pack.IsInstallable, false, canOpenLicense),
            OptionalFontPackStatusKind.Partial => new OptionalFontActionState(pack.IsInstallable, true, canOpenLicense),
            OptionalFontPackStatusKind.InstalledByMarkLeaf => new OptionalFontActionState(false, true, canOpenLicense),
            OptionalFontPackStatusKind.InstalledExternally => new OptionalFontActionState(false, false, canOpenLicense),
            _ => new OptionalFontActionState(false, false, false),
        };
    }
}

internal enum OptionalFontErrorKind
{
    Cancelled,
    Network,
    HttpStatus,
    DigestMismatch,
    CorruptArchive,
    UnexpectedPostScriptNames,
    UnavailablePack,
    RegistrationFailed,
    Io,
}

internal sealed class OptionalFontInstallException(OptionalFontErrorKind kind, string message, Exception? inner = null)
    : Exception(message, inner)
{
    public OptionalFontErrorKind Kind { get; } = kind;

    /// <summary>Kind 为 HttpStatus 时的 HTTP 状态码。</summary>
    public int? HttpStatusCode { get; init; }
}

internal enum OptionalFontInstallStage
{
    Downloading,
    Verifying,
    Installed,
    Uninstalling,
}

internal readonly record struct OptionalFontInstallProgress(
    OptionalFontInstallStage Stage,
    OptionalFontPack Pack,
    int Index,
    int Total);

/// <summary>
/// Windows 字体系统里 MarkLeaf 用得到的那几个动作。真正的实现是 WindowsFontSystem；
/// 测试里换成只动临时目录、不碰注册表的实现。
/// </summary>
internal interface IOptionalFontSystem
{
    /// <summary>字体在系统里的位置：系统字体目录、登记在别处的，或者「文件在当前用户
    /// 字体目录里且已登记」。当前用户目录里没登记的同名文件不算，那是上次卸载留下的残文件。</summary>
    string? FindInstalledFontPath(string fileName);

    /// <summary>该字体若由当前用户安装，应该在的位置。</summary>
    string UserFontPath(string fileName);

    /// <summary>把校验过的字体文件放到 [target]。</summary>
    void InstallFontFile(string stagedFile, string target);

    bool FontFileExists(string path);

    /// <summary>登记一个字体文件（当前用户），失败抛 RegistrationFailed。</summary>
    void RegisterFont(string path);

    /// <summary>取消登记。文件正被占用、这一会话里卸不掉时也要把登记删掉，重启后不再加载。</summary>
    void UnregisterFont(string path);

    /// <summary>删除字体文件；删不掉（正被占用）抛 IOException。</summary>
    void DeleteFontFile(string path);

    /// <summary>通知正在运行的程序字体变了。</summary>
    void NotifyFontsChanged();
}

/// <summary>
/// MarkLeaf 在当前用户字体目录里装过哪些字体的记录。Windows 的用户字体目录是系统、
/// 资源管理器和 MarkLeaf 共用的，从文件本身分不出是谁装的：有这份记录，卸载时才只动
/// MarkLeaf 自己装的，不会把用户自己装的字体删掉。
/// </summary>
internal sealed class OptionalFontRecord
{
    private sealed class Data
    {
        public Dictionary<string, List<string>> Packs { get; set; } = new(StringComparer.Ordinal);

        /// <summary>卸载时正被占用、没能删掉的文件，下次有机会再删。</summary>
        public List<string> PendingDelete { get; set; } = [];
    }

    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true };

    private readonly string _path;
    private Data _data = new();

    public OptionalFontRecord(string path)
    {
        _path = path;
        Load();
    }

    private void Load()
    {
        if (!File.Exists(_path))
        {
            return;
        }
        try
        {
            _data = JsonSerializer.Deserialize<Data>(File.ReadAllText(_path)) ?? new Data();
        }
        catch (Exception exception) when (exception is IOException or JsonException or UnauthorizedAccessException)
        {
            // 读不出来的记录当作空的：后果只是不再认领以前装的字体，下次保存时会被覆盖
            _data = new Data();
        }
    }

    /// <summary>MarkLeaf 给某个字体包装了哪些文件。</summary>
    public HashSet<string> FilesInstalledByMarkLeaf(string packId) =>
        _data.Packs.TryGetValue(packId, out var files)
            ? new HashSet<string>(files, StringComparer.OrdinalIgnoreCase)
            : new HashSet<string>(StringComparer.OrdinalIgnoreCase);

    public void SetPack(string packId, IEnumerable<string> fileNames) =>
        _data.Packs[packId] = fileNames.Distinct(StringComparer.OrdinalIgnoreCase).ToList();

    public void RemovePack(string packId) => _data.Packs.Remove(packId);

    public void DeleteLater(string path)
    {
        if (!_data.PendingDelete.Contains(path, StringComparer.OrdinalIgnoreCase))
        {
            _data.PendingDelete.Add(path);
        }
    }

    public IReadOnlyList<string> PendingDelete => _data.PendingDelete;

    /// <summary>再试一次删掉上次没删掉的文件；还删不掉的继续留着。</summary>
    public void RetryPendingDeletes(IOptionalFontSystem system)
    {
        if (_data.PendingDelete.Count == 0)
        {
            return;
        }
        var remaining = new List<string>();
        foreach (var path in _data.PendingDelete)
        {
            try
            {
                system.DeleteFontFile(path);
            }
            catch (IOException)
            {
                remaining.Add(path);
            }
        }
        if (remaining.Count == _data.PendingDelete.Count)
        {
            return;
        }
        _data.PendingDelete = remaining;
        Save();
    }

    public void Save()
    {
        var directory = Path.GetDirectoryName(_path);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }
        // 没有什么可记的就别留一个空文件
        if (_data.Packs.Count == 0 && _data.PendingDelete.Count == 0)
        {
            try
            {
                File.Delete(_path);
            }
            catch (IOException)
            {
                // 删不掉的空记录不影响任何判断
            }
            return;
        }
        var temporary = _path + ".tmp";
        File.WriteAllText(temporary, JsonSerializer.Serialize(_data, Options));
        File.Move(temporary, _path, overwrite: true);
    }
}

/// <summary>
/// 可选字体的安装/卸载/状态。校验链与 macOS、安卓相同：ZIP 的 SHA-256 → 归档条目清单
/// → 每个字体的 PostScript 名称，全部通过才动系统；任何一步失败都不改动已有安装。
/// </summary>
internal sealed class OptionalFontInstaller
{
    private const string UserAgent = "MarkLeaf/1.7.10 Windows";

    private static string DefaultRecordPath =>
        Path.Combine(ApplicationPaths.Create().DataDirectory, "optional-fonts.json");

    private readonly IOptionalFontSystem _system;
    private readonly OptionalFontRecord _record;
    private readonly HttpMessageHandler? _handler;

    public OptionalFontInstaller(
        IOptionalFontSystem? system = null,
        string? recordPath = null,
        HttpMessageHandler? handler = null)
    {
        _system = system ?? new WindowsFontSystem();
        _record = new OptionalFontRecord(recordPath ?? DefaultRecordPath);
        _handler = handler;
    }

    /// <summary>应用启动时调用。卸载时正被占用的字体文件（多半是本应用自己的编辑器在用）当时只清了登记，
    /// 文件留到这时删：占用它们的进程已经退出。还删不掉的继续留着。</summary>
    public static void DeleteLeftoverFontFiles(IOptionalFontSystem? system = null, string? recordPath = null)
    {
        try
        {
            new OptionalFontRecord(recordPath ?? DefaultRecordPath).RetryPendingDeletes(system ?? new WindowsFontSystem());
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            // 记录文件读写不了，或者还有文件被占用：下次启动再说
        }
    }

    public OptionalFontPackStatus Status(OptionalFontPack pack)
    {
        if (pack.UnavailableReason is { } reason)
        {
            return new OptionalFontPackStatus(OptionalFontPackStatusKind.Unavailable, reason);
        }
        var recorded = _record.FilesInstalledByMarkLeaf(pack.Id);
        var available = 0;
        var byMarkLeaf = 0;
        foreach (var file in pack.Files)
        {
            var located = _system.FindInstalledFontPath(file.FileName);
            if (located is null)
            {
                continue;
            }
            available++;
            if (recorded.Contains(file.FileName)
                && string.Equals(located, _system.UserFontPath(file.FileName), StringComparison.OrdinalIgnoreCase))
            {
                byMarkLeaf++;
            }
        }
        var complete = available == pack.Files.Count;
        if (complete && byMarkLeaf > 0)
        {
            return new OptionalFontPackStatus(OptionalFontPackStatusKind.InstalledByMarkLeaf);
        }
        if (complete)
        {
            return new OptionalFontPackStatus(OptionalFontPackStatusKind.InstalledExternally);
        }
        // 记录里有、文件却不在了（用户从设置里卸掉过）也算不完整：可以重新安装把缺的补上
        if (available > 0 || recorded.Count > 0)
        {
            return new OptionalFontPackStatus(OptionalFontPackStatusKind.Partial);
        }
        return new OptionalFontPackStatus(OptionalFontPackStatusKind.Missing);
    }

    /// <summary>缺少字体的排版样式：包没装或不完整的那些。不可自动安装的包不计入。</summary>
    public IReadOnlySet<string> StylesWithMissingFonts() =>
        OptionalFontCatalog.Packs
            .Where(pack => Status(pack).Kind is OptionalFontPackStatusKind.Missing or OptionalFontPackStatusKind.Partial)
            .Select(pack => pack.StyleId)
            .ToHashSet(StringComparer.Ordinal);

    public async Task InstallAsync(
        IReadOnlyList<OptionalFontPack> packs,
        IProgress<OptionalFontInstallProgress>? progress,
        CancellationToken cancellationToken)
    {
        var directory = Path.Combine(Path.GetTempPath(), "MarkLeaf", "optional-fonts", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        try
        {
            for (var index = 0; index < packs.Count; index++)
            {
                var pack = packs[index];
                switch (Status(pack).Kind)
                {
                    case OptionalFontPackStatusKind.InstalledByMarkLeaf:
                    case OptionalFontPackStatusKind.InstalledExternally:
                        continue;
                    case OptionalFontPackStatusKind.Unavailable:
                        throw new OptionalFontInstallException(
                            OptionalFontErrorKind.UnavailablePack, $"pack is not installable: {pack.Id}");
                }
                var number = index + 1;
                progress?.Report(new OptionalFontInstallProgress(OptionalFontInstallStage.Downloading, pack, number, packs.Count));
                var zipPath = Path.Combine(directory, pack.AssetName);
                await DownloadAsync(OptionalFontCatalog.AssetUri(pack), zipPath, cancellationToken).ConfigureAwait(false);
                progress?.Report(new OptionalFontInstallProgress(OptionalFontInstallStage.Verifying, pack, number, packs.Count));
                await Task.Run(() => InstallDownloadedArchive(zipPath, pack), cancellationToken).ConfigureAwait(false);
                progress?.Report(new OptionalFontInstallProgress(OptionalFontInstallStage.Installed, pack, number, packs.Count));
            }
        }
        catch (Exception exception)
        {
            throw Classify(exception, cancellationToken);
        }
        finally
        {
            try
            {
                Directory.Delete(directory, recursive: true);
            }
            catch (IOException)
            {
                // 临时目录删不掉不影响安装结果
            }
        }
    }

    private async Task DownloadAsync(Uri uri, string zipPath, CancellationToken cancellationToken)
    {
        try
        {
            // 测试里注入的处理器由测试自己处置；平时每次下载用一个新的
            using var client = _handler is null
                ? new HttpClient { Timeout = TimeSpan.FromMinutes(15) }
                : new HttpClient(_handler, disposeHandler: false) { Timeout = TimeSpan.FromMinutes(15) };
            client.DefaultRequestHeaders.UserAgent.ParseAdd(UserAgent);
            client.DefaultRequestHeaders.Accept.ParseAdd("application/zip");
            using var response = await client
                .GetAsync(uri, HttpCompletionOption.ResponseHeadersRead, cancellationToken)
                .ConfigureAwait(false);
            if (!response.IsSuccessStatusCode)
            {
                throw new OptionalFontInstallException(
                    OptionalFontErrorKind.HttpStatus, $"HTTP {(int)response.StatusCode}")
                {
                    HttpStatusCode = (int)response.StatusCode,
                };
            }
            await using var source = await response.Content.ReadAsStreamAsync(cancellationToken).ConfigureAwait(false);
            await using var target = File.Create(zipPath);
            await source.CopyToAsync(target, cancellationToken).ConfigureAwait(false);
        }
        catch (Exception exception)
        {
            throw Classify(exception, cancellationToken);
        }
    }

    private static Exception Classify(Exception exception, CancellationToken cancellationToken) => exception switch
    {
        OptionalFontInstallException typed => typed,
        _ when cancellationToken.IsCancellationRequested && exception is OperationCanceledException =>
            new OptionalFontInstallException(OptionalFontErrorKind.Cancelled, "cancelled", exception),
        OperationCanceledException => new OptionalFontInstallException(OptionalFontErrorKind.Network, "timed out", exception),
        HttpRequestException => new OptionalFontInstallException(OptionalFontErrorKind.Network, exception.Message, exception),
        IOException => new OptionalFontInstallException(OptionalFontErrorKind.Io, exception.Message, exception),
        UnauthorizedAccessException => new OptionalFontInstallException(OptionalFontErrorKind.Io, exception.Message, exception),
        _ => exception,
    };

    /// <summary>校验下载好的字体包并安装，返回这次新装上的文件。整包摘要 → 条目清单 →
    /// 逐个字体的 PostScript 名称，全部通过才往系统里放；中途失败会把这次装上的撤回。</summary>
    public IReadOnlyList<string> InstallDownloadedArchive(string zipPath, OptionalFontPack pack)
    {
        string digest;
        using (var stream = File.OpenRead(zipPath))
        {
            digest = Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
        }
        if (!OptionalFontCatalog.ValidatesSha256(digest, pack))
        {
            throw new OptionalFontInstallException(OptionalFontErrorKind.DigestMismatch, "downloaded file failed verification");
        }
        var stage = Path.Combine(Path.GetDirectoryName(zipPath)!, "stage-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        try
        {
            using var archive = OpenArchive(zipPath);
            var validated = Validate(archive, pack);
            foreach (var file in pack.Files)
            {
                var entry = archive.FindEntry(validated.FontEntries[file.FileName])
                    ?? throw new OptionalFontInstallException(OptionalFontErrorKind.CorruptArchive, $"entry is missing: {file.FileName}");
                var target = Path.Combine(stage, file.FileName);
                using (var output = File.Create(target))
                {
                    Extract(archive, entry, output);
                }
                var actual = FontNameReader.PostScriptName(target);
                if (actual is null || !file.PostScriptNames.SequenceEqual([actual]))
                {
                    throw new OptionalFontInstallException(
                        OptionalFontErrorKind.UnexpectedPostScriptNames, $"unexpected PostScript name in {file.FileName}");
                }
            }
            // 清单声明了随附许可证文件的，上面已经要求它在归档里；字体装进的是系统共用的
            // 用户字体目录，许可证文件没有地方随字体一起放，条款由「查看许可证」指向
            return InstallVerifiedFiles(pack, stage);
        }
        catch (OptionalFontInstallException)
        {
            throw;
        }
        catch (IOException exception)
        {
            throw new OptionalFontInstallException(OptionalFontErrorKind.Io, exception.Message, exception);
        }
        finally
        {
            try
            {
                Directory.Delete(stage, recursive: true);
            }
            catch (IOException)
            {
                // 校验用的临时文件删不掉不影响安装结果
            }
        }
    }

    private static OptionalFontZipArchive OpenArchive(string zipPath)
    {
        try
        {
            return new OptionalFontZipArchive(zipPath);
        }
        catch (IOException exception)
        {
            throw new OptionalFontInstallException(OptionalFontErrorKind.CorruptArchive, exception.Message, exception);
        }
    }

    private static ValidatedOptionalFontArchive Validate(OptionalFontZipArchive archive, OptionalFontPack pack)
    {
        try
        {
            var names = archive.Entries.Select(entry => entry.Name).ToList();
            return OptionalFontCatalog.ValidatedArchiveEntries(names, pack);
        }
        catch (OptionalFontArchiveException exception)
        {
            throw new OptionalFontInstallException(OptionalFontErrorKind.CorruptArchive, exception.Message, exception);
        }
    }

    private static void Extract(OptionalFontZipArchive archive, OptionalFontZipArchive.Entry entry, Stream output)
    {
        try
        {
            archive.Extract(entry, output);
        }
        catch (IOException exception)
        {
            throw new OptionalFontInstallException(OptionalFontErrorKind.CorruptArchive, exception.Message, exception);
        }
    }

    /// <summary>系统里已经有的字体（所有用户装过的，或 MarkLeaf 之前装的）跳过，只装缺的。</summary>
    private IReadOnlyList<string> InstallVerifiedFiles(OptionalFontPack pack, string stage)
    {
        _record.RetryPendingDeletes(_system);
        var recorded = _record.FilesInstalledByMarkLeaf(pack.Id);
        var placed = new List<string>();
        try
        {
            foreach (var file in pack.Files)
            {
                var target = _system.UserFontPath(file.FileName);
                var existing = _system.FindInstalledFontPath(file.FileName);
                if (existing is not null)
                {
                    if (string.Equals(existing, target, StringComparison.OrdinalIgnoreCase))
                    {
                        recorded.Add(file.FileName);
                    }
                    continue;
                }
                // 目录里留着一份没登记的同名文件（上次卸载时被占用没删掉，或用户手工放进去的）：
                // 内容没经过校验，不沿用，换成校验过的这一份
                if (_system.FontFileExists(target))
                {
                    _system.DeleteFontFile(target);
                }
                _system.InstallFontFile(Path.Combine(stage, file.FileName), target);
                placed.Add(target);
                _system.RegisterFont(target);
                recorded.Add(file.FileName);
            }
        }
        catch (Exception exception)
        {
            foreach (var target in placed)
            {
                try
                {
                    _system.UnregisterFont(target);
                }
                catch (OptionalFontInstallException)
                {
                    // 撤回时再失败也只能到这里：登记会在下一次卸载时再试
                }
                try
                {
                    _system.DeleteFontFile(target);
                }
                catch (IOException)
                {
                    _record.DeleteLater(target);
                }
            }
            throw Classify(exception, CancellationToken.None);
        }
        _record.SetPack(pack.Id, recorded);
        _record.Save();
        _system.NotifyFontsChanged();
        return placed;
    }

    /// <summary>只移除 MarkLeaf 自己装的字体；系统里原有的不动。被占用删不掉的文件登记已清除，
    /// 重启后不再加载，文件留到下次再删。</summary>
    public void Uninstall(OptionalFontPack pack)
    {
        _record.RetryPendingDeletes(_system);
        var recorded = _record.FilesInstalledByMarkLeaf(pack.Id);
        if (recorded.Count == 0)
        {
            return;
        }
        foreach (var fileName in recorded)
        {
            var target = _system.UserFontPath(fileName);
            _system.UnregisterFont(target);
            try
            {
                _system.DeleteFontFile(target);
            }
            catch (IOException)
            {
                _record.DeleteLater(target);
            }
        }
        _record.RemovePack(pack.Id);
        _record.Save();
        _system.NotifyFontsChanged();
    }
}

/// <summary>真正的 Windows 字体系统：当前用户的字体目录 + HKCU 的字体登记。</summary>
internal sealed class WindowsFontSystem : IOptionalFontSystem
{
    private const string FontsRegistryPath = @"Software\Microsoft\Windows NT\CurrentVersion\Fonts";

    private static string WindowsDirectory => Environment.GetFolderPath(Environment.SpecialFolder.Windows);

    public string UserFontPath(string fileName) => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Microsoft", "Windows", "Fonts", fileName);

    // 字体登记按文件名索引。一台机器上的字体有几百个，每个字体文件各扫一遍登记表要花上
    // 一两百毫秒（打开字体窗口、主题设置窗口都在界面线程上查），所以只在第一次用到时扫一遍，
    // 装卸字体之后作废重来。
    private Dictionary<string, string>? _registeredByFileName;

    private Dictionary<string, string> RegisteredByFileName =>
        _registeredByFileName ??= ReadRegisteredFonts();

    private static Dictionary<string, string> ReadRegisteredFonts()
    {
        var result = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var root in new[] { Registry.CurrentUser, Registry.LocalMachine })
        {
            using var key = root.OpenSubKey(FontsRegistryPath);
            if (key is null)
            {
                continue;
            }
            foreach (var valueName in key.GetValueNames())
            {
                if (key.GetValue(valueName) is not string value)
                {
                    continue;
                }
                // 登记在别处的也算（旧式安装器把字体放在自己的目录里）；同一个文件名登记在两处时，
                // 先看到的那个（当前用户的）优先
                var registered = Path.IsPathRooted(value) ? value : Path.Combine(WindowsDirectory, "Fonts", value);
                result.TryAdd(Path.GetFileName(registered), registered);
            }
        }
        return result;
    }

    public string? FindInstalledFontPath(string fileName)
    {
        var systemPath = Path.Combine(WindowsDirectory, "Fonts", fileName);
        if (File.Exists(systemPath))
        {
            return systemPath;
        }
        if (RegisteredByFileName.TryGetValue(fileName, out var registered) && File.Exists(registered))
        {
            return registered;
        }
        return null;
    }

    public void InstallFontFile(string stagedFile, string target)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        File.Copy(stagedFile, target, overwrite: false);
    }

    public bool FontFileExists(string path) => File.Exists(path);

    public void RegisterFont(string path)
    {
        if (NativeMethods.AddFontResourceEx(path, 0, nint.Zero) == 0)
        {
            throw new OptionalFontInstallException(OptionalFontErrorKind.RegistrationFailed, $"AddFontResourceEx failed: {path}");
        }
        using var key = Registry.CurrentUser.CreateSubKey(FontsRegistryPath)
            ?? throw new OptionalFontInstallException(OptionalFontErrorKind.RegistrationFailed, "the per-user font registry key could not be opened");
        key.SetValue(Path.GetFileNameWithoutExtension(path) + " (TrueType)", path);
    }

    public void UnregisterFont(string path)
    {
        // 字体正被别的进程用着时这里返回 0：这一会话里卸不掉，但登记照删，重启后不再加载
        NativeMethods.RemoveFontResourceEx(path, 0, nint.Zero);
        using var key = Registry.CurrentUser.OpenSubKey(FontsRegistryPath, writable: true);
        if (key is null)
        {
            return;
        }
        var valueName = Path.GetFileNameWithoutExtension(path) + " (TrueType)";
        if (key.GetValue(valueName) is string value && string.Equals(value, path, StringComparison.OrdinalIgnoreCase))
        {
            key.DeleteValue(valueName);
        }
    }

    public void DeleteFontFile(string path) => File.Delete(path);

    // 装卸字体之后登记表变了，下次再查时重读
    public void NotifyFontsChanged()
    {
        _registeredByFileName = null;
        NativeMethods.PostMessage((nint)0xFFFF, 0x001D, 0, 0); // HWND_BROADCAST, WM_FONTCHANGE
    }
}
