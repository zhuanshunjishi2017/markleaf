using MarkLeaf.Editor;

namespace MarkLeaf.Tests;

[TestClass]
public sealed class EditorWebRootResolutionTests
{
    private string? _root;

    // 布局对齐 dotnet run 的输出: <root>/app/bin/Release/out 为 exe 目录,
    // 其下的 EditorWeb 是配置目录(空)。候选一为 <exe 目录>/../EditorWeb,
    // 候选二为 <exe 目录>/../../../EditorWeb, 即项目目录下的 EditorWeb。
    private string AppBase => Path.Combine(_root!, "app", "bin", "Release", "out");

    private string Configured => Path.Combine(AppBase, "EditorWeb");

    private string Sibling => Path.Combine(_root!, "app", "bin", "Release", "EditorWeb");

    private string RepositoryLayout => Path.Combine(_root!, "app", "EditorWeb");

    [TestInitialize]
    public void CreateRoot()
    {
        _root = Path.Combine(Path.GetTempPath(), "markleaf-editor-web-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Configured);
    }

    [TestCleanup]
    public void DeleteRoot()
    {
        if (_root != null && Directory.Exists(_root))
        {
            Directory.Delete(_root, true);
        }
    }

    private static void PlaceEditor(string directory)
    {
        Directory.CreateDirectory(directory);
        File.WriteAllText(Path.Combine(directory, "index.html"), "<html></html>");
    }

    [TestMethod]
    public void KeepsTheConfiguredDirectoryWhenItHoldsTheEditor()
    {
        PlaceEditor(Configured);

        Assert.AreEqual(Configured, EditorHostController.ResolveEditorWebRoot(Configured, AppBase, new TestLogger()));
    }

    [TestMethod]
    public void FallsBackToTheEditorWebNextToTheConfiguredDirectory()
    {
        PlaceEditor(Sibling);

        Assert.AreEqual(Sibling, EditorHostController.ResolveEditorWebRoot(Configured, AppBase, new TestLogger()));
    }

    [TestMethod]
    public void FallsBackToTheRepositoryLayoutEditorWeb()
    {
        PlaceEditor(RepositoryLayout);

        Assert.AreEqual(RepositoryLayout, EditorHostController.ResolveEditorWebRoot(Configured, AppBase, new TestLogger()));
    }

    [TestMethod]
    public void PrefersTheNearestCandidateWhenBothExist()
    {
        PlaceEditor(Sibling);
        PlaceEditor(RepositoryLayout);

        Assert.AreEqual(Sibling, EditorHostController.ResolveEditorWebRoot(Configured, AppBase, new TestLogger()));
    }

    [TestMethod]
    public void ReturnsTheConfiguredDirectoryWhenNoCandidateHoldsTheEditor()
    {
        Assert.AreEqual(Configured, EditorHostController.ResolveEditorWebRoot(Configured, AppBase, new TestLogger()));
    }
}
