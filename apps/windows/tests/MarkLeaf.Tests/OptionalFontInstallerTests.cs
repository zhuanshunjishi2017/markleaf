using System.Net;
using System.Text;
using MarkLeaf.Services.OptionalFonts;

namespace MarkLeaf.Tests;

/// <summary>
/// 安装、卸载和状态的流程。字体系统换成只动临时目录的假实现，不碰真的注册表；
/// 归档读取、名称校验这些单步的判据在 OptionalFontSharedVectorTests 里，和 macOS、安卓共用。
/// </summary>
[TestClass]
public sealed class OptionalFontInstallerTests
{
    private OptionalFontTestSupport.FakeFontSystem _system = null!;
    private string _work = "";
    private string _recordPath = "";

    [TestInitialize]
    public void SetUp()
    {
        _system = new OptionalFontTestSupport.FakeFontSystem();
        _work = Path.Combine(_system.Root, "work");
        Directory.CreateDirectory(_work);
        _recordPath = Path.Combine(_system.Root, "optional-fonts.json");
    }

    [TestCleanup]
    public void TearDown() => _system.DeleteAll();

    private OptionalFontInstaller Installer(HttpMessageHandler? handler = null) => new(_system, _recordPath, handler);

    private string WriteZip(byte[] bytes)
    {
        var path = Path.Combine(_work, Guid.NewGuid().ToString("N") + ".zip");
        File.WriteAllBytes(path, bytes);
        return path;
    }

    private OptionalFontPackStatus Status(OptionalFontInstaller installer, OptionalFontPack pack) => installer.Status(pack);

    private static OptionalFontPackStatus StatusOf(OptionalFontPackStatusKind kind) => new(kind);

    [TestMethod]
    public void InstallVerifiesEveryStepAndRecordsWhatItInstalled()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);

        var installed = Installer().InstallDownloadedArchive(WriteZip(zip), pack);

        CollectionAssert.AreEquivalent(
            new[] { _system.UserFontPath("alpha.ttf"), _system.UserFontPath("beta.otf") }, installed.ToArray());
        Assert.HasCount(2, _system.Registered);
        Assert.AreEqual(1, _system.Notifications);
        Assert.Contains("\"vector\"", File.ReadAllText(_recordPath), "the record should name the pack");
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.InstalledByMarkLeaf), Status(Installer(), pack));
    }

    /// <summary>1.7.2 汇文/朝华包的形状：条目名是 GBK、没有 UTF-8 标志，还带一个目录条目。</summary>
    [TestMethod]
    public void AGbkPackWithoutTheUtf8FlagInstalls()
    {
        var zip = OptionalFontTestSupport.BuildZip(
            new(Convert.FromHexString("4D61726B4C6561662D666F6E747061636B2D566563746F722F"), []),
            new(Convert.FromHexString("4D61726B4C6561662D666F6E747061636B2D566563746F722FBBE3CEC4CFF2C1BF2E545446"), OptionalFontTestSupport.Font("windows-and-macintosh-records.ttf"), Utf8Flag: false),
            new(Convert.FromHexString("4D61726B4C6561662D666F6E747061636B2D566563746F722FB3AFC84198CBEE7D412E6F7466"), OptionalFontTestSupport.Font("cff-open-type.otf"), Utf8Flag: false));
        var pack = new OptionalFontPack(
            "gbk-vector", "vector", "GBK Vector", "gbk.zip", OptionalFontTestSupport.Sha256(zip),
            new OptionalFontLicense("Vector License", "https://example.invalid/vector-license", null),
            [
                new OptionalFontFile("汇文向量", "汇文向量.TTF", ["AlphaTest"]),
                new OptionalFontFile("朝华标题", "朝華標題A.otf", ["CffName"]),
            ]);

        Installer().InstallDownloadedArchive(WriteZip(zip), pack);

        Assert.IsTrue(File.Exists(_system.UserFontPath("汇文向量.TTF")));
        Assert.IsTrue(File.Exists(_system.UserFontPath("朝華標題A.otf")));
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.InstalledByMarkLeaf), Status(Installer(), pack));
    }

    [TestMethod]
    public void ADigestMismatchInstallsNothing()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip) with { Sha256 = new string('0', 64) };

        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => Installer().InstallDownloadedArchive(WriteZip(zip), pack));

        Assert.AreEqual(OptionalFontErrorKind.DigestMismatch, error.Kind);
        Assert.IsEmpty(_system.Registered);
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.Missing), Status(Installer(), pack));
    }

    [TestMethod]
    public void AFontThatIsNotTheOneTheManifestNamesInstallsNothing()
    {
        // 条目名是 alpha.ttf，里面装的却是另一个字体
        var zip = OptionalFontTestSupport.PackZip(alpha: OptionalFontTestSupport.Font("macintosh-record-only.ttf"));
        var pack = OptionalFontTestSupport.VectorPack(zip);

        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => Installer().InstallDownloadedArchive(WriteZip(zip), pack));

        Assert.AreEqual(OptionalFontErrorKind.UnexpectedPostScriptNames, error.Kind);
        Assert.IsEmpty(_system.Registered);
    }

    [TestMethod]
    public void AMissingLicenseFileInstallsNothing()
    {
        var zip = OptionalFontTestSupport.PackZip(withLicense: false);
        var pack = OptionalFontTestSupport.VectorPack(zip);

        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => Installer().InstallDownloadedArchive(WriteZip(zip), pack));

        Assert.AreEqual(OptionalFontErrorKind.CorruptArchive, error.Kind);
        Assert.IsEmpty(_system.Registered);
    }

    [TestMethod]
    public void AnUnexpectedFontFileInstallsNothing()
    {
        var zip = OptionalFontTestSupport.PackZip(extraEntry: "extra.ttf");
        var pack = OptionalFontTestSupport.VectorPack(zip);

        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => Installer().InstallDownloadedArchive(WriteZip(zip), pack));

        Assert.AreEqual(OptionalFontErrorKind.CorruptArchive, error.Kind);
        Assert.IsEmpty(_system.Registered);
    }

    [TestMethod]
    public void AFileThatIsNotAZipInstallsNothing()
    {
        var bytes = Encoding.UTF8.GetBytes("this is not a zip file, not even close");
        var pack = OptionalFontTestSupport.VectorPack(bytes);

        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => Installer().InstallDownloadedArchive(WriteZip(bytes), pack));

        Assert.AreEqual(OptionalFontErrorKind.CorruptArchive, error.Kind);
    }

    [TestMethod]
    public void FontsAlreadyOnTheSystemAreLeftAlone()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);
        var installer = Installer();
        _system.External.Add("alpha.ttf");

        installer.InstallDownloadedArchive(WriteZip(zip), pack);

        CollectionAssert.AreEquivalent(new[] { _system.UserFontPath("beta.otf") }, _system.Registered.ToArray());
        Assert.IsFalse(File.Exists(_system.UserFontPath("alpha.ttf")), "a font the system already had must not be copied again");
        // 包里的字体都齐了，其中至少一个是 MarkLeaf 装的
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.InstalledByMarkLeaf), Status(installer, pack));

        installer.Uninstall(pack);

        Assert.IsEmpty(_system.Registered);
        Assert.IsFalse(File.Exists(_system.UserFontPath("beta.otf")));
        // 别的途径装的那个不动：包里只剩它，所以是不完整而不是已安装
        Assert.Contains("alpha.ttf", _system.External);
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.Partial), Status(installer, pack));
    }

    [TestMethod]
    public void AFailedRegistrationRollsBackThisRun()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);
        _system.FailRegistration = path => path.EndsWith("beta.otf", StringComparison.OrdinalIgnoreCase);

        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => Installer().InstallDownloadedArchive(WriteZip(zip), pack));

        Assert.AreEqual(OptionalFontErrorKind.RegistrationFailed, error.Kind);
        Assert.IsEmpty(_system.Registered);
        Assert.IsFalse(File.Exists(_system.UserFontPath("alpha.ttf")));
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.Missing), Status(Installer(), pack));
    }

    /// <summary>字体正被占用时文件删不掉：登记一定要清掉，文件留到下次再删。</summary>
    [TestMethod]
    public void AFileInUseIsUnregisteredNowAndDeletedLater()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);
        var installer = Installer();
        installer.InstallDownloadedArchive(WriteZip(zip), pack);
        var locked = _system.UserFontPath("alpha.ttf");
        _system.Locked.Add(locked);

        installer.Uninstall(pack);

        Assert.IsEmpty(_system.Registered, "every registration must be gone");
        Assert.IsTrue(File.Exists(locked), "the file that is in use is still there");
        Assert.IsFalse(File.Exists(_system.UserFontPath("beta.otf")));
        Assert.AreEqual(StatusOf(OptionalFontPackStatusKind.Missing), Status(installer, pack));
        Assert.Contains("PendingDelete", File.ReadAllText(_recordPath), "the leftover is remembered");

        _system.Locked.Clear();
        installer.Uninstall(pack);

        Assert.IsFalse(File.Exists(locked), "the leftover is deleted once it is no longer in use");
    }

    /// <summary>卸载时被占用的文件在应用下次启动时删掉：那时占用它的编辑器进程已经退出。</summary>
    [TestMethod]
    public void LeftoverFilesAreDeletedWhenTheAppNextStarts()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);
        var installer = Installer();
        installer.InstallDownloadedArchive(WriteZip(zip), pack);
        var locked = _system.UserFontPath("alpha.ttf");
        _system.Locked.Add(locked);
        installer.Uninstall(pack);
        Assert.IsTrue(File.Exists(locked));
        _system.Locked.Clear();

        OptionalFontInstaller.DeleteLeftoverFontFiles(_system, _recordPath);

        Assert.IsFalse(File.Exists(locked));
        Assert.IsEmpty(new OptionalFontRecord(_recordPath).PendingDelete);

        // 没有登记要删的文件时，启动清理什么都不写
        var untouched = Path.Combine(_system.Root, "fresh", "optional-fonts.json");
        OptionalFontInstaller.DeleteLeftoverFontFiles(_system, untouched);
        Assert.IsFalse(File.Exists(untouched));
    }

    [TestMethod]
    public void StatusSeparatesMissingExternalPartialAndMarkLeaf()
    {
        var pack = OptionalFontTestSupport.VectorPack(OptionalFontTestSupport.PackZip());
        var installer = Installer();
        Assert.AreEqual(OptionalFontPackStatusKind.Missing, Status(installer, pack).Kind);

        _system.External.Add("alpha.ttf");
        Assert.AreEqual(OptionalFontPackStatusKind.Partial, Status(installer, pack).Kind);

        _system.External.Add("beta.otf");
        Assert.AreEqual(OptionalFontPackStatusKind.InstalledExternally, Status(installer, pack).Kind);

        // 只剩一个在系统里：不完整
        _system.External.Remove("beta.otf");
        Assert.AreEqual(OptionalFontPackStatusKind.Partial, Status(installer, pack).Kind);
    }

    [TestMethod]
    public void AnUnavailablePackIsNeitherInstalledNorCountedAsMissing()
    {
        var installer = Installer();
        var zip = OptionalFontTestSupport.PackZip();
        var withheld = OptionalFontTestSupport.VectorPack(zip) with
        {
            StyleId = "solo",
            License = null,
            UnavailableReason = "条款还没有出处。",
        };

        var status = Status(installer, withheld);
        Assert.AreEqual(OptionalFontPackStatusKind.Unavailable, status.Kind);
        Assert.AreEqual("条款还没有出处。", status.Reason);
        // 这个样式名下只有这一个包：缺不缺无从判断，不标缺字体
        Assert.DoesNotContain("solo", installer.StylesWithMissingFonts());
        var error = Assert.ThrowsExactly<OptionalFontInstallException>(() => installer.InstallDownloadedArchive(WriteZip(zip), withheld));
        Assert.AreEqual(OptionalFontErrorKind.CorruptArchive, error.Kind);
        Assert.IsEmpty(_system.Registered);
    }

    [TestMethod]
    public void StylesWithoutTheirPacksAreFlagged()
    {
        CollectionAssert.AreEquivalent(new[] { "latex", "notebook", "retro-print" }, Installer().StylesWithMissingFonts().ToArray());

        // Computer Modern 的字体都齐了，LaTeX 就不再标缺字体
        var modern = OptionalFontCatalog.Packs.Single(pack => pack.Id == "computer-modern");
        foreach (var file in modern.Files)
        {
            _system.Registered.Add(_system.UserFontPath(file.FileName));
        }
        var record = new OptionalFontRecord(_recordPath);
        record.SetPack("computer-modern", modern.Files.Select(file => file.FileName));
        record.Save();

        CollectionAssert.AreEquivalent(new[] { "notebook", "retro-print" }, Installer().StylesWithMissingFonts().ToArray());
    }

    private sealed class SynchronousProgress(Action<OptionalFontInstallProgress> report) : IProgress<OptionalFontInstallProgress>
    {
        public void Report(OptionalFontInstallProgress value) => report(value);
    }

    [TestMethod]
    public async Task DownloadRunsTheWholeFlow()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);
        var installer = Installer(new OptionalFontTestSupport.FakeHandler(_ => new HttpResponseMessage(HttpStatusCode.OK)
        {
            Content = new ByteArrayContent(zip),
        }));
        var stages = new List<OptionalFontInstallStage>();

        await installer.InstallAsync([pack], new SynchronousProgress(progress => stages.Add(progress.Stage)), CancellationToken.None);

        CollectionAssert.AreEqual(
            new[] { OptionalFontInstallStage.Downloading, OptionalFontInstallStage.Verifying, OptionalFontInstallStage.Installed }, stages);
        Assert.AreEqual(OptionalFontPackStatusKind.InstalledByMarkLeaf, Status(installer, pack).Kind);
        Assert.HasCount(2, _system.Registered);
    }

    [TestMethod]
    public async Task AnHttpResponseErrorStopsBeforeTouchingTheSystem()
    {
        var pack = OptionalFontTestSupport.VectorPack(OptionalFontTestSupport.PackZip());
        var installer = Installer(new OptionalFontTestSupport.FakeHandler(_ => new HttpResponseMessage(HttpStatusCode.NotFound)));

        var error = await Assert.ThrowsExactlyAsync<OptionalFontInstallException>(() => installer.InstallAsync([pack], null, CancellationToken.None));

        Assert.AreEqual(OptionalFontErrorKind.HttpStatus, error.Kind);
        Assert.AreEqual(404, error.HttpStatusCode);
        Assert.IsEmpty(_system.Registered);
    }

    [TestMethod]
    public async Task CancellingTheDownloadReportsCancelled()
    {
        var pack = OptionalFontTestSupport.VectorPack(OptionalFontTestSupport.PackZip());
        var installer = Installer(new OptionalFontTestSupport.HangingHandler());
        using var cancellation = new CancellationTokenSource(TimeSpan.FromMilliseconds(200));

        var error = await Assert.ThrowsExactlyAsync<OptionalFontInstallException>(
            () => installer.InstallAsync([pack], null, cancellation.Token));

        Assert.AreEqual(OptionalFontErrorKind.Cancelled, error.Kind);
        Assert.IsEmpty(_system.Registered);
    }

    [TestMethod]
    public async Task APackThatIsAlreadyInstalledIsSkippedWithoutDownloading()
    {
        var zip = OptionalFontTestSupport.PackZip();
        var pack = OptionalFontTestSupport.VectorPack(zip);
        var requests = 0;
        var installer = Installer(new OptionalFontTestSupport.FakeHandler(_ =>
        {
            requests++;
            return new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(zip) };
        }));
        _system.External.Add("alpha.ttf");
        _system.External.Add("beta.otf");

        await installer.InstallAsync([pack], null, CancellationToken.None);

        Assert.AreEqual(0, requests);
    }
}
