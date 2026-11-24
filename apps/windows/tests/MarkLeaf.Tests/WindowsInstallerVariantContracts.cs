namespace MarkLeaf.Tests;

[TestClass]
public sealed class WindowsInstallerVariantContracts
{
    [TestMethod]
    public void SlimInstallersCannotOverwriteASelfContainedInstallation()
    {
        var script = File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Setup", "markleaf.iss"));

        var code = script[script.IndexOf("[Code]", StringComparison.Ordinal)..];
        var prepare = System.Text.RegularExpressions.Regex.Match(code,
            @"#if SelfContained == ""0""(?:(?!#endif)[\s\S])*?function PrepareToInstall\([\s\S]*?\bend;");
        Assert.IsTrue(prepare.Success, "Slim setup must check the selected /DIR before copying files.");
        // Assert on behaviour only — never on how the directory is spelled.
        // The check must test for both self-contained markers and refuse with
        // a localised message. How the target directory is obtained
        // ({app} vs WizardDirValue, inline vs a local variable) is covered by
        // SlimRuntimeCheckDoesNotExpandAppBeforeTheWizardInitializesIt.
        Assert.Contains("'hostfxr.dll'", prepare.Value);
        Assert.Contains("'MarkLeaf.self-contained'", prepare.Value);
        Assert.Contains("Result := CustomMessage('SlimRuntimeConflict')", prepare.Value);
        Assert.Contains("MarkLeaf.self-contained", script);
        Assert.Contains("Type: files; Name: \"{app}\\MarkLeaf.self-contained\"", script);
    }

    [TestMethod]
    public void SlimRuntimeCheckDoesNotExpandAppBeforeTheWizardInitializesIt()
    {
        var script = File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Setup", "markleaf.iss"));
        var code = script[(script.IndexOf("[Code]", StringComparison.Ordinal)..)];
        var initializeSetupStart = code.IndexOf("function InitializeSetup", StringComparison.Ordinal);
        var prepareToInstallStart = code.IndexOf("function PrepareToInstall", StringComparison.Ordinal);

        Assert.IsGreaterThanOrEqualTo(0, initializeSetupStart);
        Assert.IsGreaterThanOrEqualTo(0, prepareToInstallStart);

        var initializeSetup = code[initializeSetupStart..prepareToInstallStart];
        var prepareToInstall = code[prepareToInstallStart..];
        Assert.DoesNotContain("ExpandConstant('{app}", initializeSetup);
        Assert.Contains("WizardDirValue", prepareToInstall);
    }
}
