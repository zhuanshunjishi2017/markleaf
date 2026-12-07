using System.Text;
using MarkLeaf.Services.OptionalFonts;

namespace MarkLeaf.Tests;

/// <summary>
/// 三端共用的可选字体测试样本（tests/fixtures/optional-fonts）在 Windows 这一侧的判据。
/// macOS 和安卓的测试读的是同一批文件、同一份期望；哪一端和大家不一样，两边的测试会各报一次。
/// </summary>
[TestClass]
public sealed class OptionalFontSharedVectorTests
{
    [TestMethod]
    public void ArchiveReaderAgreesWithTheSharedFixtures()
    {
        var failures = new List<string>();
        using var document = OptionalFontTestSupport.LoadJson("zip-cases.json");
        foreach (var testCase in document.RootElement.GetProperty("cases").EnumerateArray())
        {
            var name = testCase.GetProperty("name").GetString()!;
            var expect = testCase.GetProperty("expect");
            var path = Path.Combine(OptionalFontTestSupport.Fixtures, "zip", name + ".zip");
            Assert.IsTrue(File.Exists(path), $"missing fixture {path}");
            if (expect.TryGetProperty("error", out _) && expect.GetProperty("error").GetBoolean())
            {
                var rejected = false;
                try
                {
                    using var archive = new OptionalFontZipArchive(path);
                }
                catch (IOException)
                {
                    rejected = true;
                }
                if (!rejected)
                {
                    failures.Add($"{name}: should have been rejected");
                }
                continue;
            }
            try
            {
                CheckArchive(name, path, expect);
            }
            catch (Exception exception)
            {
                failures.Add(exception.Message);
            }
        }
        Assert.IsEmpty(failures, string.Join("\n", failures));
    }

    private static void CheckArchive(string name, string path, System.Text.Json.JsonElement expect)
    {
        using var archive = new OptionalFontZipArchive(path);
        var expectedEntries = expect.GetProperty("entries").EnumerateArray().ToList();
        CollectionAssert.AreEqual(
            expectedEntries.Select(entry => entry.GetProperty("name").GetString()).ToArray(),
            archive.Entries.Select(entry => entry.Name).ToArray(),
            $"{name}: entries");
        var extractFails = OptionalFontTestSupport.Strings(expect, "extractFails");
        foreach (var expected in expectedEntries)
        {
            var entryName = expected.GetProperty("name").GetString()!;
            var entry = archive.FindEntry(entryName);
            Assert.IsNotNull(entry, $"{name}: entry {entryName} is missing");
            if (expected.TryGetProperty("data", out var data) && !extractFails.Contains(entryName))
            {
                Assert.AreEqual(data.GetString(), Encoding.UTF8.GetString(archive.ExtractToArray(entry)), $"{name}: {entryName}");
            }
            else
            {
                Assert.Throws<IOException>(() => archive.ExtractToArray(entry), $"{name}: extracting {entryName} should have failed");
            }
        }
    }

    [TestMethod]
    public void ArchiveValidationAgreesWithTheSharedFixtures()
    {
        using var document = OptionalFontTestSupport.LoadJson("archive-cases.json");
        var packs = document.RootElement.GetProperty("packs").EnumerateObject()
            .ToDictionary(property => property.Name, property => VectorPack(property.Value), StringComparer.Ordinal);
        var failures = new List<string>();
        foreach (var testCase in document.RootElement.GetProperty("cases").EnumerateArray())
        {
            var name = testCase.GetProperty("name").GetString()!;
            var pack = packs[testCase.TryGetProperty("pack", out var packId) ? packId.GetString()! : "default"];
            var entries = testCase.GetProperty("entries").EnumerateArray().Select(entry => entry.GetString()!).ToList();
            var expect = testCase.GetProperty("expect");
            ValidatedOptionalFontArchive? validated = null;
            OptionalFontArchiveException? error = null;
            try
            {
                validated = OptionalFontCatalog.ValidatedArchiveEntries(entries, pack);
            }
            catch (OptionalFontArchiveException exception)
            {
                error = exception;
            }
            var expectedError = expect.TryGetProperty("error", out var kind) ? kind.GetString() : null;
            if (expectedError is null)
            {
                if (error is not null)
                {
                    failures.Add($"{name}: should have been accepted, got {error.Kind}");
                    continue;
                }
                CollectionAssert.AreEquivalent(OptionalFontTestSupport.Strings(expect, "fonts").ToArray(), validated!.FontEntries.Keys.ToArray(), $"{name}: fonts");
                CollectionAssert.AreEqual(
                    OptionalFontTestSupport.Strings(expect, "licenseEntry").ToArray(),
                    validated.LicenseEntry is { } license ? new[] { license } : Array.Empty<string>(),
                    $"{name}: license entry");
            }
            else
            {
                var kindName = error is null ? "accepted" : char.ToLowerInvariant(error.Kind.ToString()[0]) + error.Kind.ToString()[1..];
                var argument = error?.Arguments.ToArray() ?? [];
                if (kindName != expectedError || !argument.SequenceEqual(OptionalFontTestSupport.Strings(expect, "argument")))
                {
                    failures.Add($"{name}: expected {expectedError} [{string.Join(", ", OptionalFontTestSupport.Strings(expect, "argument"))}], got {kindName} [{string.Join(", ", argument)}]");
                }
            }
        }
        Assert.IsEmpty(failures, string.Join("\n", failures));
    }

    private static OptionalFontPack VectorPack(System.Text.Json.JsonElement definition)
    {
        var license = definition.GetProperty("license");
        return new OptionalFontPack(
            definition.GetProperty("id").GetString()!,
            definition.GetProperty("styleId").GetString()!,
            definition.GetProperty("displayName").GetString()!,
            definition.GetProperty("assetName").GetString()!,
            definition.GetProperty("sha256").GetString()!,
            license.ValueKind == System.Text.Json.JsonValueKind.Null
                ? null
                : new OptionalFontLicense(
                    license.GetProperty("name").GetString()!,
                    license.GetProperty("url").GetString()!,
                    license.GetProperty("fileName").GetString()),
            definition.GetProperty("files").EnumerateArray().Select(file => new OptionalFontFile(
                file.GetProperty("displayName").GetString()!,
                file.GetProperty("fileName").GetString()!,
                file.GetProperty("postScriptNames").EnumerateArray().Select(name => name.GetString()!).ToArray())).ToList(),
            definition.TryGetProperty("unavailableReason", out var reason) ? reason.GetString() : null);
    }

    [TestMethod]
    public void PostScriptNameReaderAgreesWithTheSharedFixtures()
    {
        var failures = new List<string>();
        using var document = OptionalFontTestSupport.LoadJson("font-cases.json");
        foreach (var testCase in document.RootElement.GetProperty("cases").EnumerateArray())
        {
            var file = testCase.GetProperty("file").GetString()!;
            var path = Path.Combine(OptionalFontTestSupport.Fixtures, "fonts", file);
            Assert.IsTrue(File.Exists(path), $"missing fixture {path}");
            var expected = testCase.GetProperty("postScriptName").GetString();
            var actual = FontNameReader.PostScriptName(path);
            if (actual != expected)
            {
                failures.Add($"{file}: expected {expected ?? "null"}, got {actual ?? "null"}");
            }
        }
        Assert.IsEmpty(failures, string.Join("\n", failures));
    }

    /// <summary>OptionalFontCatalog.Generated.cs 必须和三端共用的 catalog.json 一致：
    /// 改了清单要重新生成（pnpm gen:optional-fonts）。</summary>
    [TestMethod]
    public void GeneratedCatalogMatchesTheSharedCatalogFile()
    {
        using var document = OptionalFontTestSupport.LoadJson("catalog.json");
        var root = document.RootElement;
        Assert.AreEqual(OptionalFontCatalog.ReleaseTag, root.GetProperty("releaseTag").GetString());
        var packs = root.GetProperty("packs").EnumerateArray().ToList();
        Assert.HasCount(packs.Count, OptionalFontCatalog.Packs, "pack count");
        for (var index = 0; index < packs.Count; index++)
        {
            var expected = packs[index];
            var pack = OptionalFontCatalog.Packs[index];
            var label = $"pack #{index} ({expected.GetProperty("id").GetString()})";
            Assert.AreEqual(expected.GetProperty("id").GetString(), pack.Id, label);
            Assert.AreEqual(expected.GetProperty("styleId").GetString(), pack.StyleId, label);
            Assert.AreEqual(expected.GetProperty("displayName").GetString(), pack.DisplayName, label);
            Assert.AreEqual(expected.GetProperty("assetName").GetString(), pack.AssetName, label);
            Assert.AreEqual(expected.GetProperty("sha256").GetString(), pack.Sha256, label);
            var license = expected.GetProperty("license");
            if (license.ValueKind == System.Text.Json.JsonValueKind.Null)
            {
                Assert.IsNull(pack.License, label);
            }
            else
            {
                Assert.IsNotNull(pack.License, label);
                Assert.AreEqual(license.GetProperty("name").GetString(), pack.License.Name, label);
                Assert.AreEqual(license.GetProperty("url").GetString(), pack.License.Url, label);
                Assert.AreEqual(license.GetProperty("fileName").GetString(), pack.License.FileName, label);
            }
            Assert.AreEqual(expected.TryGetProperty("unavailableReason", out var reason) ? reason.GetString() : null, pack.UnavailableReason, label);
            var files = expected.GetProperty("files").EnumerateArray().ToList();
            Assert.HasCount(files.Count, pack.Files, label);
            for (var fileIndex = 0; fileIndex < files.Count; fileIndex++)
            {
                var file = files[fileIndex];
                var actual = pack.Files[fileIndex];
                var fileLabel = $"{label} file #{fileIndex}";
                Assert.AreEqual(file.GetProperty("displayName").GetString(), actual.DisplayName, fileLabel);
                Assert.AreEqual(file.GetProperty("fileName").GetString(), actual.FileName, fileLabel);
                CollectionAssert.AreEqual(
                    file.GetProperty("postScriptNames").EnumerateArray().Select(name => name.GetString()).ToArray(),
                    actual.PostScriptNames,
                    fileLabel);
            }
        }
    }

    /// <summary>
    /// 1.7.2 Release 上的真实字体包（三个共约 190 MB，不入库）：目录用环境变量 MARKLEAF_FONTPACK_DIR
    /// 指定，没设就跳过。摘要、条目清单、每个字体的 PostScript 名称都按清单过一遍，走的是安装时的同一段代码。
    /// </summary>
    [TestMethod]
    public void RealReleasePacksMatchTheCatalog()
    {
        var directory = Environment.GetEnvironmentVariable("MARKLEAF_FONTPACK_DIR");
        if (string.IsNullOrWhiteSpace(directory))
        {
            Assert.Inconclusive("Set MARKLEAF_FONTPACK_DIR to the folder holding the release font packs.");
        }

        var failures = new List<string>();
        foreach (var pack in OptionalFontCatalog.Packs)
        {
            var path = Path.Combine(directory!, pack.AssetName);
            if (!File.Exists(path))
            {
                failures.Add($"{pack.AssetName}: missing");
                continue;
            }
            string digest;
            using (var input = File.OpenRead(path))
            {
                digest = OptionalFontTestSupport.Sha256(input);
            }
            if (!OptionalFontCatalog.ValidatesSha256(digest, pack))
            {
                failures.Add($"{pack.AssetName}: digest {digest}, catalog says {pack.Sha256}");
                continue;
            }
            try
            {
                using var archive = new OptionalFontZipArchive(path);
                var validated = OptionalFontCatalog.ValidatedArchiveEntries(
                    archive.Entries.Select(entry => entry.Name).ToList(),
                    pack);
                foreach (var (fileName, entryName) in validated.FontEntries)
                {
                    using var output = new MemoryStream();
                    archive.Extract(archive.FindEntry(entryName)!, output);
                    output.Position = 0;
                    var actual = FontNameReader.PostScriptName(output);
                    var expected = pack.Files.Single(file => file.FileName == fileName).PostScriptNames;
                    if (!expected.SequenceEqual([actual]))
                    {
                        failures.Add($"{pack.AssetName}/{fileName}: expected [{string.Join(", ", expected)}], got {actual ?? "null"}");
                    }
                }
            }
            catch (Exception exception)
            {
                failures.Add($"{pack.AssetName}: {exception.Message}");
            }
        }

        Assert.IsEmpty(failures, string.Join("\n", failures));
    }
}
