using System.Diagnostics;
using System.Drawing.Imaging;
using System.Text;
using System.Text.Json;
using MarkLeaf.Documents;
using MarkLeaf.Services;
using MarkLeaf.Services.Logging;
using MarkLeaf.Services.Settings;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Controls;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace MarkLeaf.Editor;

internal sealed class EditorHostController : IDisposable
{
    internal const string EditorHostName = "editor.example";
    internal const string AssetHostName = "assets.example";

    private static readonly object EnvironmentLock = new();
    private static readonly Dictionary<string, Task<CoreWebView2Environment>> EnvironmentTasks =
        new(StringComparer.OrdinalIgnoreCase);
    private readonly WebView2 _webView;
    private readonly EditorLoadingView _loadingView;
    private readonly EditorSession _session;
    private readonly EditorMenuCommandScope _menuCommands;
    private readonly IAppLogger _logger;
    private readonly string _editorWebPath;
    private readonly string _webView2UserDataDirectory;
    private readonly Uri _editorUri;
    private readonly Action _stateChanged;
    private readonly Action<string>? _hostMessageTransport;
    private readonly Queue<Action> _readyActions = new();
    private readonly Dictionary<string, TaskCompletionSource<EditorSnapshot>> _snapshotRequests =
        new(StringComparer.Ordinal);
    private readonly Dictionary<string, TaskCompletionSource<EditorCommandResult>> _commandRequests =
        new(StringComparer.Ordinal);
    private readonly Dictionary<string, TaskCompletionSource<EditorSelectionExport>> _selectionExportRequests =
        new(StringComparer.Ordinal);
    private readonly Dictionary<string, TaskCompletionSource<string>> _exportRequests =
        new(StringComparer.Ordinal);
    private readonly Stopwatch _initializationTimer = new();
    private CancellationTokenSource? _initializationCancellation;
    private CancellationTokenSource? _readyTimeoutCancellation;
    private bool _eventsAttached;
    private readonly Dictionary<string, TaskCompletionSource<MermaidImageExportPayload>> _mermaidImageRequests = new(StringComparer.Ordinal);
    private bool _disposed;
    private bool _failureShown;
    private bool _documentLoaded;
    private Guid? _lastDocumentId;
    private long _lastDocumentRevision;
    private string _lastDocumentMarkdown = string.Empty;
    private bool _lastDocumentReadOnly;
    private bool _lastDocumentInitialDirty;
    private string? _lastSavedMarkdown;
    private bool _lastDocumentSourceMode;
    private string? _lastDocumentType;
    private string? _lastDocumentPath;
    private ReadingAnchor? _lastDocumentReadingAnchor;
    private bool _replayDocumentAfterNavigation;

    public event EventHandler? Ready;

    public event EventHandler<EditorMessage>? DocumentLoaded;

    public event EventHandler<EditorSelectionChanged>? SelectionChanged;

    public event EventHandler<EditorMessage>? SnapshotReceived;

    public event EventHandler<EditorMessage>? DirtyChanged;

    public event EventHandler<EditorCommandStatus>? CommandStateChanged;

    public event EventHandler<EditorStatus>? EditorStatusChanged;

    public event EventHandler<EditorContextMenuRequest>? ContextMenuRequested;

    public event EventHandler<EditorBlockMenuRequest>? BlockMenuRequested;

    public event EventHandler<EditorCodeBlockLanguageRequest>? CodeBlockLanguageRequested;

    public event EventHandler<string>? CopyCodeBlockRequested;

    public event EventHandler? MermaidEditRequested;

    public event EventHandler<EditorFindResult>? FindResultReceived;

    public event EventHandler<EditorOutline>? OutlineChanged;

    public event EventHandler<int?>? OutlineSelectionChanged;

    public event EventHandler<string>? OpenLinkRequested;

    public event EventHandler<DroppedFiles>? FilesDropped;

    public event EventHandler? PasteImageRequested;

    public event EventHandler<double>? ZoomWheelRequested;

    public event EventHandler<UnsafeEmphasisRequest>? UnsafeEmphasisRequested;

    public event EventHandler? FootnoteDefinitionMissing;
    public event EventHandler? FootnoteReferenceMissing;

    /// <summary>
    /// 编辑器请求格式化一段代码。Payload 含 code/language，可选 startLine/endLine
    /// （1 起始、闭区间，只格式化选区行时出现）。宿主完成格式化后必须以相同
    /// requestId 回 codeFormatResult，否则编辑器 15 秒后超时提示。
    /// </summary>
    public event EventHandler<CodeFormatRequest>? CodeFormatRequested;

    public EditorHostController(
        WebView2 webView,
        EditorLoadingView loadingView,
        EditorSession session,
        IAppLogger logger,
        string editorWebPath,
        string webView2UserDataDirectory,
        Action stateChanged,
        Action<string>? hostMessageTransport = null)
    {
        _webView = webView;
        _loadingView = loadingView;
        _session = session;
        _menuCommands = new EditorMenuCommandScope(() => _session.DocumentId);
        _logger = logger;
        _editorWebPath = ResolveEditorWebRoot(editorWebPath, AppContext.BaseDirectory, logger);
        _webView2UserDataDirectory = webView2UserDataDirectory;
        _editorUri = CreateVersionedEditorUri(_editorWebPath);
        _stateChanged = stateChanged;
        _hostMessageTransport = hostMessageTransport;
        _loadingView.RetryRequested += (_, _) => _ = RetryAsync();
    }

    public EditorLifecycleState State => _session.State;

    public bool IsReady => State == EditorLifecycleState.Ready;

    public bool IsDocumentLoaded => IsReady && _documentLoaded;

    public static Task PrewarmEnvironmentAsync(string userDataDirectory)
        => GetEnvironmentAsync(userDataDirectory);

    private static Task<CoreWebView2Environment> GetEnvironmentAsync(string userDataDirectory)
    {
        var fullPath = Path.GetFullPath(userDataDirectory);
        lock (EnvironmentLock)
        {
            if (!EnvironmentTasks.TryGetValue(fullPath, out var task)
                || task.IsCanceled
                || task.IsFaulted)
            {
                Directory.CreateDirectory(fullPath);
                task = CoreWebView2Environment.CreateAsync(userDataFolder: fullPath);
                EnvironmentTasks[fullPath] = task;
            }

            return task;
        }
    }

    public Point EditorPointToScreen(EditorContextMenuRequest request)
    {
        return EditorPointToScreen(request.ClientX, request.ClientY);
    }

    public Point EditorPointToScreen(EditorBlockMenuRequest request)
    {
        return EditorPointToScreen(request.ClientX, request.ClientY);
    }

    public Point EditorPointToScreen(double clientX, double clientY)
    {
        var devicePoint = EditorCoordinateConverter.CssToDevicePoint(
            clientX,
            clientY,
            _webView.DeviceDpi,
            _webView.ZoomFactor);
        return _webView.PointToScreen(devicePoint);
    }

    public async Task InitializeAsync()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (State != EditorLifecycleState.NotStarted)
        {
            return;
        }

        // 回退探测已在构造函数里完成;到这里仍找不到,给出带路径的详细指引。
        if (!File.Exists(Path.Combine(_editorWebPath, "index.html")))
        {
            Fail(
                Loc.Get("editor.resourceMissing")
                + Environment.NewLine
                + Loc.Get("editor.resourceMissingDetail")
                + Environment.NewLine
                + $"Searched: {_editorWebPath}",
                null);
            return;
        }

        _initializationTimer.Restart();
        _session.TransitionTo(EditorLifecycleState.Initializing);
        ShowLoading(Loc.Get("editor.initMessage"), Loc.Get("editor.initDetail"));
        NotifyStateChanged();

        try
        {
            _initializationCancellation = new CancellationTokenSource(TimeSpan.FromSeconds(20));
            if (_webView.CoreWebView2 is null)
            {
                var environment = await GetEnvironmentAsync(_webView2UserDataDirectory)
                    .WaitAsync(_initializationCancellation.Token);
                var controllerOptions = environment.CreateCoreWebView2ControllerOptions();
                controllerOptions.AllowHostInputProcessing = true;
                var themeColors = ColorThemeService.GetActiveColors();
                if (themeColors.TryGetValue("bg-primary", out var bgColor))
                {
                    controllerOptions.DefaultBackgroundColor = bgColor;
                    _webView.DefaultBackgroundColor = bgColor;
                    _loadingView.SetThemeBackground(bgColor);
                }
                await _webView.EnsureCoreWebView2Async(environment, controllerOptions).WaitAsync(_initializationCancellation.Token);
            }
            else
            {
                // 失败后重试时控件可能已带着初始化完成的 CoreWebView2（例如
                // 首次环境创建超时但 WebView2 随后完成初始化）。对已初始化的
                // 控件再次 EnsureCoreWebView2Async 会因 options 实例不同抛
                // ArgumentException，让重试永远失败——直接复用现有实例。
                _initializationCancellation.Cancel();
            }
            await _webView.CoreWebView2!.AddScriptToExecuteOnDocumentCreatedAsync(
                CreateDocumentCreatedScript(_webView.DefaultBackgroundColor));
            ConfigureCoreWebView2();

            _session.TransitionTo(EditorLifecycleState.LoadingPage);
            ShowLoading(Loc.Get("editor.loadingMessage"), Loc.Get("editor.loadingDetail"));
            NotifyStateChanged();
            _webView.Source = _editorUri;
            BeginReadyTimeout();
        }
        catch (OperationCanceledException exception)
        {
            Fail(Loc.Get("editor.timeout"), exception);
        }
        catch (Exception exception)
        {
            Fail(Loc.Get("editor.runtimeFailed"), exception);
        }
    }

    public async Task RetryAsync()
    {
        if (State != EditorLifecycleState.Failed)
        {
            return;
        }

        _initializationCancellation?.Cancel();
        _readyTimeoutCancellation?.Cancel();
        _session.ResetForRetry();
        _failureShown = false;
        _webView.Visible = false;
        _loadingView.ShowLoading(Loc.Get("editor.retrying"), Loc.Get("editor.retryingDetail"));
        NotifyStateChanged();
        await InitializeAsync();
    }

    public void LoadDocument(string markdown)
    {
        LoadDocument(Guid.NewGuid(), 0, markdown);
    }

    public void LoadDocument(
        Guid documentId,
        long revision,
        string markdown,
        bool readOnly = false,
        string? documentType = null,
        string? documentPath = null,
        int? visualSelectionFrom = null,
        int? visualSelectionTo = null,
        int? sourceSelectionFrom = null,
        int? sourceSelectionTo = null,
        double scrollTop = 0,
        bool restoreViewState = true,
        ReadingAnchor? readingAnchor = null,
        bool initialDirty = false,
        string? savedMarkdown = null,
        bool sourceMode = false)
    {
        _lastDocumentId = documentId;
        foreach (var request in _mermaidImageRequests.Values) request.TrySetCanceled();
        _mermaidImageRequests.Clear();
        _lastDocumentRevision = revision;
        _lastDocumentMarkdown = markdown;
        _lastDocumentReadOnly = readOnly;
        _lastDocumentInitialDirty = initialDirty;
        _lastSavedMarkdown = savedMarkdown;
        _lastDocumentSourceMode = sourceMode;
        _lastDocumentType = documentType;
        _lastDocumentPath = documentPath;
        _lastDocumentReadingAnchor = readingAnchor;
        EnqueueOrRun(() =>
        {
            _session.StartDocument(documentId, revision);
            _documentLoaded = false;
            Post("loadDocument", new
            {
                markdown,
                readOnly,
                initialDirty,
                savedMarkdown,
                sourceMode,
                documentType,
                documentPath,
                visualSelection = visualSelectionFrom is { } visualFrom
                    && visualSelectionTo is { } visualTo
                    ? new { from = visualFrom, to = visualTo }
                    : null,
                sourceSelection = sourceSelectionFrom is { } sourceFrom
                    && sourceSelectionTo is { } sourceTo
                    ? new { from = sourceFrom, to = sourceTo }
                    : null,
                scrollTop = double.IsFinite(scrollTop) && scrollTop >= 0 ? scrollTop : 0,
                restoreViewState,
                readingAnchor = readingAnchor?.ToPayload(),
            });
        });
    }

    public void SetDocumentType(string documentType)
    {
        EnqueueOrRun(() => Post("setDocumentType", new { documentType }));
    }

    public void SetDocumentPath(string? documentPath)
    {
        _lastDocumentPath = documentPath;
    }

    public string RequestSnapshot()
    {
        var requestId = Guid.NewGuid().ToString("N");
        EnqueueOrRun(() =>
        {
            var registeredId = _session.RegisterRequest("snapshot", requestId);
            Post("requestSnapshot", requestId: registeredId);
        });
        return requestId;
    }

    public async Task<EditorSnapshot> RequestSnapshotAsync(
        TimeSpan? timeout = null,
        CancellationToken cancellationToken = default)
    {
        var requestId = Guid.NewGuid().ToString("N");
        var completion = new TaskCompletionSource<EditorSnapshot>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        _snapshotRequests.Add(requestId, completion);
        EnqueueOrRun(() =>
        {
            var registeredId = _session.RegisterRequest("snapshot", requestId);
            Post("requestSnapshot", requestId: registeredId);
        });

        using var timeoutCancellation = new CancellationTokenSource(timeout ?? TimeSpan.FromSeconds(10));
        using var linkedCancellation = CancellationTokenSource.CreateLinkedTokenSource(
            timeoutCancellation.Token,
            cancellationToken);
        using var registration = linkedCancellation.Token.Register(
            () => completion.TrySetCanceled(linkedCancellation.Token));
        try
        {
            return await completion.Task;
        }
        finally
        {
            _snapshotRequests.Remove(requestId);
        }
    }

    public void ApplyCssVariables(float lineHeight, int fontSize, int maxWidth, int sourceFontSize, string sourceFontFamily = "", string sourceCjkFontFamily = "", string cjkLang = "", bool visualCjkAutoSpacing = true, bool ignoreMaxWidth = false, bool visualAdaptiveJustification = false, bool allowTableColumnResize = true)
    {
        var parts = new List<string>();
        if (!string.IsNullOrWhiteSpace(sourceFontFamily))
            parts.Add($"\"{sourceFontFamily.Replace("\"", "\\\"")}\"");
        if (!string.IsNullOrWhiteSpace(sourceCjkFontFamily))
            parts.Add($"\"{sourceCjkFontFamily.Replace("\"", "\\\"")}\"");
        parts.Add("monospace");
        var fontFamilyValue = string.Join(", ", parts);
        var payload = System.Text.Json.JsonSerializer.Serialize(new
        {
            lineHeight = CultureInvariant($"{lineHeight:F2}"),
            fontSize = $"{fontSize}px",
            maxWidth = $"{maxWidth}px",
            sourceFontSize = $"{sourceFontSize}px",
            sourceFontFamily = fontFamilyValue,
            cjkLanguage = cjkLang,
            visualCjkAutoSpacing,
            visualAdaptiveJustification,
            allowTableColumnResize,
            ignoreMaxWidth,
            usePointerAnchor = false,
            anchorX = (double?)null,
            anchorY = (double?)null,
        });
        var script = $$"""
            (() => {
              const payload = {{payload}};
              if (typeof window.__markleafApplyVisualVariables === 'function') {
                window.__markleafApplyVisualVariables(payload);
              } else {
                document.documentElement.style.setProperty('--ml-line-height', payload.lineHeight);
                document.documentElement.style.setProperty('--ml-font-size', payload.fontSize);
                document.documentElement.style.setProperty('--ml-max-width', payload.maxWidth);
                document.documentElement.style.setProperty('--ml-source-font-size', payload.sourceFontSize);
                document.documentElement.style.setProperty('--ml-source-font-family', payload.sourceFontFamily);
                document.documentElement.setAttribute('lang', payload.cjkLanguage);
                document.documentElement.style.setProperty('--ml-cjk-lang', payload.cjkLanguage);
                document.documentElement.classList.toggle('markleaf-cjk-autospace', payload.visualCjkAutoSpacing);
                document.documentElement.classList.toggle('markleaf-ignore-max-width', payload.ignoreMaxWidth === true);
              }
            })();
            """;
        EnqueueOrRun(() =>
        {
            if (_webView.CoreWebView2 is not null)
                _webView.CoreWebView2.ExecuteScriptAsync(script);
        });
    }

    public void ApplySourceSettings(int indentWidth)
    {
        EnqueueOrRun(() => Post("command", new { command = "setSourceIndent", text = indentWidth.ToString() }));
    }

    public void ApplyAutoConvertUnsafeEmphasis(bool enabled)
    {
        EnqueueOrRun(() => Post("command", new { command = "setAutoConvertUnsafeEmphasis", text = enabled ? "1" : "0" }));
    }

    public void ApplyMarkdownEditingSettings(EditorSettings settings)
    {
        var payload = BuildMarkdownEditingSettingsPayload(settings);
        EnqueueOrRun(() => Post("command", new { command = "setMarkdownEditingSettings", text = payload }));
    }

    /// <summary>构造 setMarkdownEditingSettings 载荷；键名与 editor-core 的共享契约一致。</summary>
    internal static string BuildMarkdownEditingSettingsPayload(EditorSettings settings)
    {
        return JsonSerializer.Serialize(new
        {
            exitBlockOnEmptyEnter = settings.ExitBlockOnEmptyEnter,
            useShiftEnterHardBreak = settings.UseShiftEnterHardBreak,
            codeFence = settings.MarkdownCodeFence,
            emphasisMarker = settings.MarkdownEmphasisMarker,
            bulletMarker = settings.MarkdownBulletMarker,
            escapeLiteralSymbols = settings.EscapeLiteralSymbols,
            escapeMarkdownLiteralSymbols = settings.EscapeMarkdownLiteralSymbols,
            codeBlockSpellcheck = settings.CodeBlockSpellcheck,
        });
    }

    /// <summary>
    /// WebView2 AreBrowserAcceleratorKeysEnabled=false 会屏蔽 Tab，
    /// 因此由宿主在 WinForms 层拦截并手动注入 Tab 键事件。
    /// </summary>
    public void ForwardTab(bool shift = false)
    {
        var shiftArg = shift ? "true" : "";
        var script = $"window.__markleaf_tab__?.({shiftArg})";
        EnqueueOrRun(() =>
        {
            if (_webView.CoreWebView2 is not null)
                _webView.CoreWebView2.ExecuteScriptAsync(script);
        });
    }

    public void ApplyAutoHideScrollbar(bool enabled)
    {
        EnqueueOrRun(() => Post("command", new { command = "setAutoHideScrollbar", text = enabled ? "1" : "0" }));
    }

    public void ApplyBlockHandleVisibility(bool enabled)
    {
        EnqueueOrRun(() => Post("command", new { command = "setBlockHandleVisible", text = enabled ? "1" : "0" }));
    }

    /// <summary>
    /// 设置只读模式。编辑器内部会拦截所有修改命令；宿主侧菜单与保存流程
    /// 仍以文档模型上的只读状态为准。
    /// </summary>
    public void SetReadOnly(bool enabled)
    {
        EnqueueOrRun(() => Post("command", new { command = "setReadOnly", text = enabled ? "1" : "0" }));
    }

    /// <summary>
    /// 保存成功后把保存的全文回传给编辑器，作为撤销脏判断基线；
    /// revision 与当前一致（无并发编辑）时才应调用，与 macOS 宿主一致。
    /// </summary>
    public void MarkSaved(string markdown)
    {
        EnqueueOrRun(() => Post("markSaved", new { markdown }));
    }

    /// <summary>
    /// 请求编辑器重新推送大纲（侧栏显隐变化后同步"大纲 N 项"状态）。
    /// </summary>
    public void RefreshOutline()
    {
        EnqueueOrRun(() => Post("refreshOutline"));
    }

    /// <summary>
    /// 下发本机可用的外部代码格式化器语言并集；编辑器据此决定代码块
    /// 菜单是否提供"用外部格式化器格式化"入口。
    /// </summary>
    public void SetCodeFormatterSettings(IReadOnlyList<string> languages)
    {
        EnqueueOrRun(() => Post("setCodeFormatterSettings", new { languages }));
    }

    /// <summary>
    /// 文档已加载后的二次视口恢复（阅读锚点、滚动位置、选区）。
    /// 与 loadDocument 内联恢复的区别是：此时布局已稳定，适合延迟校正。
    /// </summary>
    public void RestoreViewport(
        double? scrollTop = null,
        (int From, int To)? selection = null,
        ReadingAnchor? readingAnchor = null)
    {
        if (scrollTop is null && selection is null && readingAnchor is null)
        {
            return;
        }

        EnqueueOrRun(() => Post("restoreViewport", new
        {
            scrollTop,
            selection = selection is { } range ? new { from = range.From, to = range.To } : null,
            readingAnchor = readingAnchor?.ToPayload(),
        }));
    }

    public void SetZoomPercent(int percent)
    {
        var zoomFactor = Math.Clamp(percent, 50, 200) / 100.0;
        EnqueueOrRun(() => _webView.ZoomFactor = zoomFactor);
    }

    public void SetWindowActive(bool active)
    {
        EnqueueOrRun(() =>
        {
            if (_webView.CoreWebView2 is null)
                return;

            _webView.CoreWebView2.ExecuteScriptAsync(
                $"window.__markleafSetWindowActive?.({(active ? "true" : "false")});");
        });
    }

    public async Task RestartEditorAsync()
    {
        if (!IsDocumentLoaded)
        {
            return;
        }

        try
        {
            var snapshot = await RequestSnapshotAsync(TimeSpan.FromSeconds(10));
            _lastDocumentMarkdown = snapshot.Markdown;
            _lastDocumentRevision = snapshot.Revision;
        }
        catch (Exception exception) when (exception is OperationCanceledException or TimeoutException)
        {
            _logger.Warning($"Editor restart snapshot failed: {exception.Message}.");
        }

        EnqueueOrRun(() =>
        {
            if (_webView.CoreWebView2 is null)
            {
                return;
            }

            _replayDocumentAfterNavigation = _lastDocumentId is not null;
            _documentLoaded = false;
            _webView.CoreWebView2.Navigate(_editorUri.ToString());
        });
    }

    public void SetEditorFocusMode(bool enabled)
    {
        EnqueueOrRun(() => Post("command", new { command = "setEditorFocusMode", text = enabled ? "1" : "0" }));
    }

    public void SetEditorTypewriterMode(bool enabled)
    {
        EnqueueOrRun(() => Post("command", new { command = "setEditorTypewriterMode", text = enabled ? "1" : "0" }));
    }

    public void ApplyStyles(string baseCss, IReadOnlyList<StyleDefinition> styles, string activeStyle)
    {
        var payload = new
        {
            baseCss,
            colorThemeCss = ColorThemeService.GetActiveThemeCss(),
            styles = styles.Select(style => new
            {
                style.Id,
                style.DisplayName,
                style.Css,
                style.DependsOn,
            }),
            activeStyle,
            // 快捷操作由同一个原生上下文菜单承载，不再启用独立 HTML 浮层。
            frontendFormatMenu = false,
        };
        EnqueueOrRun(() => Post("applyStyles", payload));
    }

    public void SendFindBarLocalization()
    {
        var payload = new
        {
            alertNote = Loc.Get("menu.paragraph.alertNote"),
            alertTip = Loc.Get("menu.paragraph.alertTip"),
            alertImportant = Loc.Get("menu.paragraph.alertImportant"),
            alertWarning = Loc.Get("menu.paragraph.alertWarning"),
            alertCaution = Loc.Get("menu.paragraph.alertCaution"),
            formatPromoteHeading = Loc.Get("formatMenu.promoteHeading"),
            formatDemoteHeading = Loc.Get("formatMenu.demoteHeading"),
        };
        EnqueueOrRun(() => Post("localizeFindBar", payload));
    }

    internal IDisposable BeginMenuCommandScope(long? menuSessionId, Func<bool> isCurrent) =>
        _menuCommands.Begin(menuSessionId, isCurrent);

    public void ExecuteCommand(
        string command,
        string? text = null,
        string? html = null,
        long? menuSessionId = null)
    {
        var scope = _menuCommands.Current;
        if (scope is not null && !scope.IsCurrent) return;
        menuSessionId ??= scope?.MenuSessionId;
        EnqueueOrRun(() =>
        {
            if (scope is null || scope.IsCurrent) Post("command", new { command, text, html, menuSessionId });
        });
    }

    public void ClearTableLayouts(Guid targetDocumentId)
    {
        EnqueueOrRun(() =>
        {
            // A queued preference action must never target a later tab/document.
            if (_lastDocumentId == targetDocumentId && _session.DocumentId == targetDocumentId && !_lastDocumentReadOnly)
                Post("command", new { command = "clearAllTableLayouts", text = targetDocumentId.ToString() });
        });
    }

    public void ClearBlockHighlight()
    {
        ExecuteCommand("clearBlockHighlight");
    }

    public void ResolveUnsafeEmphasis(string requestId, string action)
    {
        if (string.IsNullOrWhiteSpace(requestId))
        {
            return;
        }

        EnqueueOrRun(() => Post("unsafeEmphasisResponse", new { action }, requestId));
    }

    public async Task<bool> ExecuteCommandAsync(
        string command,
        string? text = null,
        double? clientX = null,
        double? clientY = null,
        TimeSpan? timeout = null,
        CancellationToken cancellationToken = default)
    {
        var result = await ExecuteCommandResultAsync(
            command, text, clientX, clientY, null, timeout, cancellationToken);
        return result.Success;
    }

    public async Task<EditorCommandResult> ExecuteCommandResultAsync(
        string command,
        string? text = null,
        double? clientX = null,
        double? clientY = null,
        string? html = null,
        TimeSpan? timeout = null,
        CancellationToken cancellationToken = default)
    {
        var scope = _menuCommands.Current;
        if (scope is not null && !scope.IsCurrent) return new EditorCommandResult(false, Error: "Context menu expired.");
        var requestId = Guid.NewGuid().ToString("N");
        var completion = new TaskCompletionSource<EditorCommandResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        _commandRequests.Add(requestId, completion);
        EnqueueOrRun(() =>
        {
            if (scope is not null && !scope.IsCurrent)
            {
                completion.TrySetResult(new EditorCommandResult(false, Error: "Context menu expired."));
                return;
            }
            var registeredId = _session.RegisterRequest("commandResult", requestId);
            Post("command", new { command, text, html, clientX, clientY, menuSessionId = scope?.MenuSessionId }, registeredId);
        });

        using var timeoutCancellation = new CancellationTokenSource(timeout ?? TimeSpan.FromSeconds(10));
        using var linkedCancellation = CancellationTokenSource.CreateLinkedTokenSource(
            timeoutCancellation.Token,
            cancellationToken);
        using var registration = linkedCancellation.Token.Register(
            () => completion.TrySetCanceled(linkedCancellation.Token));
        try
        {
            return await completion.Task;
        }
        finally
        {
            _commandRequests.Remove(requestId);
        }
    }

    public async Task<MermaidImageExportPayload> RequestMermaidImageExportAsync(string format, CancellationToken cancellationToken = default)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (format is not ("png" or "svg")) throw new ArgumentException("Unknown image format.", nameof(format));
        var documentId = _session.DocumentId;
        var revision = _session.ConfirmedRevision;
        var requestId = Guid.NewGuid().ToString("N");
        var completion = new TaskCompletionSource<MermaidImageExportPayload>(TaskCreationOptions.RunContinuationsAsynchronously);
        _mermaidImageRequests.Add(requestId, completion);
        EnqueueOrRun(() =>
        {
            if (_session.DocumentId != documentId || _session.ConfirmedRevision != revision) { completion.TrySetCanceled(); return; }
            _session.RegisterRequest("mermaidImageExport", requestId);
            Post("command", new { command = "exportMermaidImage", text = format }, requestId);
        });
        try
        {
            var result = await completion.Task.WaitAsync(TimeSpan.FromSeconds(30), cancellationToken);
            if (_disposed || _session.DocumentId != documentId || _session.ConfirmedRevision != revision) throw new OperationCanceledException("Export target changed.");
            return result;
        }
        finally { _mermaidImageRequests.Remove(requestId); _session.CompleteRequest(requestId, "mermaidImageExport"); }
    }

    public async Task<EditorSelectionExport> RequestSelectionExportAsync(
        TimeSpan? timeout = null,
        CancellationToken cancellationToken = default)
    {
        var scope = _menuCommands.Current;
        if (scope is not null && !scope.IsCurrent) throw new OperationCanceledException("Context menu expired.");
        var requestId = Guid.NewGuid().ToString("N");
        var completion = new TaskCompletionSource<EditorSelectionExport>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        _selectionExportRequests.Add(requestId, completion);
        EnqueueOrRun(() =>
        {
            if (scope is not null && !scope.IsCurrent) { completion.TrySetCanceled(); return; }
            var registeredId = _session.RegisterRequest("selectionExport", requestId);
            Post("command", new { command = "exportSelection", menuSessionId = scope?.MenuSessionId }, registeredId);
        });

        using var timeoutCancellation = new CancellationTokenSource(timeout ?? TimeSpan.FromSeconds(10));
        using var linkedCancellation = CancellationTokenSource.CreateLinkedTokenSource(
            timeoutCancellation.Token,
            cancellationToken);
        using var registration = linkedCancellation.Token.Register(
            () => completion.TrySetCanceled(linkedCancellation.Token));
        try
        {
            return await completion.Task;
        }
        finally
        {
            _selectionExportRequests.Remove(requestId);
        }
    }

    public async Task<string> RequestExportAsync(
        string format,
        string style,
        string header,
        string footer,
        int fontSize,
        float lineHeight,
        int maxWidth,
        bool visualCjkAutoSpacing,
        string? colorSchemeCss = null,
        string? title = null,
        bool keepTablesTogether = false,
        bool keepHeadingsWithNextBlock = false,
        string? webTitle = null,
        TimeSpan? timeout = null,
        CancellationToken cancellationToken = default)
    {
        var requestId = Guid.NewGuid().ToString("N");
        var completion = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        _exportRequests.Add(requestId, completion);
        var options = System.Text.Json.JsonSerializer.Serialize(new
        {
            format,
            style,
            header,
            footer,
            fontSize,
            lineHeight,
            maxWidth,
            visualCjkAutoSpacing,
            colorSchemeCss,
            title,
            webTitle,
            keepTablesTogether,
            keepHeadingsWithNextBlock,
        });
        EnqueueOrRun(() =>
        {
            var registeredId = _session.RegisterRequest("exportContent", requestId);
            Post("command", new { command = "exportDocument", text = options }, registeredId);
        });

        using var timeoutCancellation = new CancellationTokenSource(timeout ?? TimeSpan.FromSeconds(30));
        using var linkedCancellation = CancellationTokenSource.CreateLinkedTokenSource(
            timeoutCancellation.Token,
            cancellationToken);
        using var registration = linkedCancellation.Token.Register(
            () => completion.TrySetCanceled(linkedCancellation.Token));
        try
        {
            return await completion.Task;
        }
        finally
        {
            _exportRequests.Remove(requestId);
        }
    }

    public async Task<byte[]> PrintExportToPdfAsync(
        string html,
        string paperSize,
        bool landscape,
        float marginTop,
        float marginBottom,
        float marginLeft,
        float marginRight,
        string headerText = "",
        string headerAlignment = "",
        string footerText = "",
        string footerAlignment = "",
        string headerFooterFontFamily = "",
        CancellationToken cancellationToken = default)
    {
        // Use CSS @page margins instead of print-setting margins so the html/body
        // background color fills the full page. @page margins apply per-page,
        // unlike body padding which only affects the first and last page.
        var pageRule = BuildPdfPageRule(
            marginTop,
            marginRight,
            marginBottom,
            marginLeft,
            headerText,
            headerAlignment,
            footerText,
            footerAlignment,
            headerFooterFontFamily);
        html = html.Replace("</style>", $"{pageRule}\n</style>");

        var tempPath = Path.Combine(Path.GetTempPath(), $"markleaf-pdf-{Guid.NewGuid():N}.html");
        await File.WriteAllTextAsync(tempPath, html, System.Text.Encoding.UTF8, cancellationToken);

        try
        {
            // 打印 WebView2 的视口必须与纸张内容区一致：否则前端脚本用
            // clientWidth 量出的“可用宽度”是 1px 视口，导致段间公式被过度缩小。
            var (widthIn, heightIn) = PaperSizeToInches(paperSize, landscape);
            var contentWidthPx = Math.Max(1, (int)Math.Round(widthIn * 96.0 - (marginLeft + marginRight) / 25.4 * 96.0));
            var contentHeightPx = Math.Max(1, (int)Math.Round(heightIn * 96.0 - (marginTop + marginBottom) / 25.4 * 96.0));

            using var printForm = new Form
            {
                ClientSize = new Size(contentWidthPx, contentHeightPx),
                ShowInTaskbar = false,
                FormBorderStyle = FormBorderStyle.None,
                StartPosition = FormStartPosition.Manual,
                Location = new Point(-32000, -32000),
            };
            var printView = new WebView2 { Dock = DockStyle.Fill };
            printForm.Controls.Add(printView);
            printForm.Show();

            var environment = await CoreWebView2Environment.CreateAsync(
                userDataFolder: _webView2UserDataDirectory);
            await printView.EnsureCoreWebView2Async(environment);
            var core = printView.CoreWebView2
                ?? throw new InvalidOperationException("PDF print WebView2 failed to initialize.");

            var loadComplete = new TaskCompletionSource<bool>(
                TaskCreationOptions.RunContinuationsAsynchronously);
            EventHandler<CoreWebView2NavigationCompletedEventArgs>? handler = null;
            handler = (_, args) =>
            {
                core.NavigationCompleted -= handler;
                if (args.IsSuccess)
                    loadComplete.TrySetResult(true);
                else
                    loadComplete.TrySetException(
                        new InvalidOperationException($"PDF export page failed to load: {args.WebErrorStatus}"));
            };
            core.NavigationCompleted += handler;
            core.Navigate(new Uri(tempPath).AbsoluteUri);
            await loadComplete.Task.WaitAsync(cancellationToken);

            // 等待 KaTeX 字体加载完成后按可用宽度缩放段间公式（幂等，可重复执行），
            // 避免字体未就绪时以回退字体度量导致公式被过度缩小。
            try
            {
                await core.ExecuteScriptAsync(
                    "document.fonts.ready.then(function () { window.__markleafFitMath && window.__markleafFitMath(); })");
            }
            catch
            {
                // 非致命：公式缩放脚本执行失败时仍继续打印，不阻断导出。
            }

            // Use the DevTools print endpoint so Chromium emits a PDF document
            // outline from the h1-h6 structure. CoreWebView2.PrintToPdfAsync
            // has no equivalent outline option.
            var printParameters = System.Text.Json.JsonSerializer.Serialize(new
            {
                landscape,
                paperWidth = widthIn,
                paperHeight = heightIn,
                marginTop = 0,
                marginBottom = 0,
                marginLeft = 0,
                marginRight = 0,
                printBackground = true,
                preferCSSPageSize = false,
                generateDocumentOutline = true,
            });
            var printResult = await core.CallDevToolsProtocolMethodAsync(
                "Page.printToPDF",
                printParameters);
            using var printDocument = JsonDocument.Parse(printResult);
            var base64 = printDocument.RootElement.GetProperty("data").GetString();
            if (string.IsNullOrWhiteSpace(base64))
                throw new InvalidOperationException("PDF export returned no data.");
            return Convert.FromBase64String(base64);
        }
        finally
        {
            try { File.Delete(tempPath); } catch { }
        }
    }

    public async Task<IReadOnlyList<string>> CaptureExportImagesAsync(
        string html,
        string outputPath,
        int contentWidth,
        int maximumImageHeight,
        float scale,
        string format,
        int jpegQuality,
        CancellationToken cancellationToken = default)
    {
        contentWidth = Math.Clamp(contentWidth, 320, 4000);
        maximumImageHeight = Math.Clamp(maximumImageHeight, 1000, 30000);
        scale = float.IsFinite(scale) ? Math.Clamp(scale, 1f, 4f) : 2f;
        format = string.Equals(format, "jpg", StringComparison.OrdinalIgnoreCase) ? "jpeg" : "png";
        jpegQuality = Math.Clamp(jpegQuality, 1, 100);

        var tempPath = Path.Combine(Path.GetTempPath(), $"markleaf-image-{Guid.NewGuid():N}.html");
        await File.WriteAllTextAsync(tempPath, html, Encoding.UTF8, cancellationToken);

        try
        {
            var viewportHeight = Math.Clamp(
                (int)Math.Ceiling(maximumImageHeight / scale),
                900,
                12000);
            using var captureForm = new Form
            {
                ClientSize = new Size(contentWidth + 112, viewportHeight),
                ShowInTaskbar = false,
                FormBorderStyle = FormBorderStyle.None,
                StartPosition = FormStartPosition.Manual,
                Location = new Point(-32000, -32000),
            };
            var captureView = new WebView2 { Dock = DockStyle.Fill };
            captureForm.Controls.Add(captureView);
            captureForm.Show();

            var environment = await CoreWebView2Environment.CreateAsync(
                userDataFolder: _webView2UserDataDirectory);
            await captureView.EnsureCoreWebView2Async(environment);
            var core = captureView.CoreWebView2
                ?? throw new InvalidOperationException("Image export WebView2 failed to initialize.");

            var loadComplete = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            EventHandler<CoreWebView2NavigationCompletedEventArgs>? handler = null;
            handler = (_, args) =>
            {
                core.NavigationCompleted -= handler;
                if (args.IsSuccess)
                    loadComplete.TrySetResult(true);
                else
                    loadComplete.TrySetException(
                        new InvalidOperationException($"Image export page failed to load: {args.WebErrorStatus}"));
            };
            core.NavigationCompleted += handler;
            core.Navigate(new Uri(tempPath).AbsoluteUri);
            await loadComplete.Task.WaitAsync(cancellationToken);

            await core.ExecuteScriptAsync(
                "Promise.all([document.fonts.ready, Promise.all(Array.from(document.images).map(function (img) { return img.complete ? Promise.resolve() : new Promise(function (resolve) { img.addEventListener('load', resolve, { once: true }); img.addEventListener('error', resolve, { once: true }); }); }))]).then(function () { window.__markleafFitMath && window.__markleafFitMath(); })");
            await Task.Delay(100, cancellationToken);

            var metricsJson = await core.ExecuteScriptAsync(
                "(function () { var root = document.getElementById('export-root'); var doc = document.querySelector('.markleaf-document'); var width = root ? Math.ceil(root.getBoundingClientRect().width) : Math.ceil(document.documentElement.clientWidth); var height = Math.ceil(root ? Math.max(root.scrollHeight, root.getBoundingClientRect().height, doc ? doc.scrollHeight : 0) : document.documentElement.scrollHeight); return JSON.stringify({ width: width, height: height }); })()");
            var metricsText = JsonSerializer.Deserialize<string>(metricsJson) ?? "{}";
            using var metrics = JsonDocument.Parse(metricsText);
            var pageWidth = Math.Max(1, Math.Min(contentWidth + 112, metrics.RootElement.GetProperty("width").GetInt32()));
            var pageHeight = Math.Max(1, metrics.RootElement.GetProperty("height").GetInt32());
            // Expand the Chromium viewport to the measured document size before
            // capturing.  This avoids captureBeyondViewport's internal tiling,
            // which can duplicate the first viewport texture and truncate the
            // last rows on long pages.
            var metricsParameters = JsonSerializer.Serialize(new
            {
                width = pageWidth,
                height = pageHeight,
                // Apply the requested output scale at the emulation layer.
                // Passing a large clip.scale makes Chromium rasterize the
                // expanded surface through a viewport texture and can repeat
                // the first viewport over the lower part of long pages.
                deviceScaleFactor = scale,
                mobile = false,
            });
            await core.CallDevToolsProtocolMethodAsync(
                "Emulation.setDeviceMetricsOverride",
                metricsParameters);
            await Task.Delay(50, cancellationToken);
            var planJson = await core.ExecuteScriptAsync(
                $"window.__markleafImagePages(Math.round({pageHeight} * {JsonSerializer.Serialize(scale)}), {JsonSerializer.Serialize(scale)}, {maximumImageHeight})");
            var pages = JsonSerializer.Deserialize<int[][]>(planJson) ?? throw new InvalidDataException("Invalid image pages");
            var parameters = JsonSerializer.Serialize(new
            {
                format = "png",
                fromSurface = true,
                captureBeyondViewport = false,
                clip = new { x = 0, y = 0, width = pageWidth, height = pageHeight, scale = 1 },
            });
            using var responseJson = JsonDocument.Parse(await core.CallDevToolsProtocolMethodAsync("Page.captureScreenshot", parameters));
            var fullBytes = Convert.FromBase64String(responseJson.RootElement.GetProperty("data").GetString() ?? "");
            try
            {
                await core.CallDevToolsProtocolMethodAsync(
                    "Emulation.clearDeviceMetricsOverride",
                    "{}");
            }
            catch
            {
                // The temporary export WebView is disposed immediately after
                // this method; failure to restore metrics is non-fatal.
            }
            using var fullStream = new MemoryStream(fullBytes);
            using var fullBitmap = new Bitmap(fullStream);
            var outputWidth = fullBitmap.Width;
            var chunkCount = pages.Length;
            var cursor = 0;
            foreach (var page in pages)
            {
                if (page.Length != 4 || page[0] != cursor || page[1] <= 0 || page[2] < 0 || page[3] < 0 ||
                    (long)page[1] + page[2] + page[3] > maximumImageHeight)
                    throw new InvalidDataException("Invalid image slice");
                cursor = checked(cursor + page[1]);
            }
            if (cursor != fullBitmap.Height) throw new InvalidDataException("Image height mismatch");
            var directory = Path.GetDirectoryName(outputPath) ?? "";
            var baseName = Path.GetFileNameWithoutExtension(outputPath);
            var extension = format == "jpeg" ? ".jpg" : ".png";
            var paths = new List<string>(chunkCount);

            for (var index = 0; index < chunkCount; index++)
            {
                cancellationToken.ThrowIfCancellationRequested();
                var y = pages[index][0];
                var height = pages[index][1];
                var top = pages[index][2];
                using var chunk = new Bitmap(outputWidth, height + top + pages[index][3], PixelFormat.Format32bppPArgb);
                using (var graphics = Graphics.FromImage(chunk))
                {
                    graphics.Clear(fullBitmap.GetPixel(0, 0));
                    graphics.DrawImage(fullBitmap, new Rectangle(0, top, outputWidth, height), new Rectangle(0, y, outputWidth, height), GraphicsUnit.Pixel);
                }
                var path = chunkCount == 1
                    ? Path.ChangeExtension(outputPath, extension)
                    : Path.Combine(directory, $"{baseName}-{index + 1:D2}{extension}");
                await using var output = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None, 64 * 1024, true);
                if (format == "jpeg")
                {
                    var encoder = ImageCodecInfo.GetImageEncoders().First(codec => codec.MimeType == "image/jpeg");
                    using var quality = new EncoderParameters(1);
                    quality.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.Quality, (long)jpegQuality);
                    chunk.Save(output, encoder, quality);
                }
                else
                {
                    chunk.Save(output, ImageFormat.Png);
                }
                paths.Add(path);
            }

            return paths;
        }
        finally
        {
            try { File.Delete(tempPath); } catch { }
        }
    }

    private static string BuildPdfPageRule(
        float marginTop,
        float marginRight,
        float marginBottom,
        float marginLeft,
        string headerText,
        string headerAlignment,
        string footerText,
        string footerAlignment,
        string headerFooterFontFamily = "")
    {
        var builder = new StringBuilder();
        builder.Append(CultureInvariant(
            $"@page {{ margin: {marginTop}mm {marginRight}mm {marginBottom}mm {marginLeft}mm; background-color: var(--bg-primary);"));
        AppendMarginBox(builder, "top", headerAlignment, headerText, headerFooterFontFamily);
        AppendMarginBox(builder, "bottom", footerAlignment, footerText, headerFooterFontFamily);
        builder.Append(" } html { background: var(--bg-primary); }");
        return builder.ToString();
    }

    private static void AppendMarginBox(
        StringBuilder builder,
        string vertical,
        string alignment,
        string text,
        string headerFooterFontFamily)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return;
        }

        var horizontal = NormalizePdfHeaderFooterAlignment(alignment);
        var content = ToCssGeneratedContent(text);
        var fontFamily = string.IsNullOrWhiteSpace(headerFooterFontFamily)
            ? "serif, \"Source Han Serif CN\", \"Noto Serif CJK CN\""
            : headerFooterFontFamily;
        var offset = vertical == "top" ? "padding-top: 6mm;" : "padding-bottom: 6mm;";
        builder.Append(CultureInvariant(
            $" @{vertical}-{horizontal} {{ content: {content}; font-family: {fontFamily}; font-size: calc(var(--ml-font-size) * 0.875); color: var(--text-primary); {offset} }}"));
    }

    private static string NormalizePdfHeaderFooterAlignment(string alignment) =>
        alignment switch
        {
            "left" => "left",
            "right" => "right",
            _ => "center",
        };

    private static string ToCssGeneratedContent(string text)
    {
        var parts = new List<string>();
        var index = 0;
        while (index < text.Length)
        {
            var pageIndex = text.IndexOf("{page}", index, StringComparison.Ordinal);
            var totalIndex = text.IndexOf("{total}", index, StringComparison.Ordinal);
            var next = MinPositive(pageIndex, totalIndex);
            if (next < 0)
            {
                AppendCssString(parts, text[index..]);
                break;
            }

            AppendCssString(parts, text[index..next]);
            if (next == pageIndex)
            {
                parts.Add("counter(page)");
                index = pageIndex + "{page}".Length;
            }
            else
            {
                parts.Add("counter(pages)");
                index = totalIndex + "{total}".Length;
            }
        }

        return parts.Count == 0 ? "\"\"" : string.Join(" ", parts);
    }

    private static int MinPositive(int first, int second) =>
        first < 0 ? second : second < 0 ? first : Math.Min(first, second);

    private static void AppendCssString(List<string> parts, string value)
    {
        if (value.Length == 0)
        {
            return;
        }

        parts.Add($"\"{EscapeCssString(value)}\"");
    }

    private static string EscapeCssString(string value)
    {
        return value
            .Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("\"", "\\\"", StringComparison.Ordinal)
            .Replace("\r\n", "\\A ", StringComparison.Ordinal)
            .Replace("\n", "\\A ", StringComparison.Ordinal)
            .Replace("\r", "\\A ", StringComparison.Ordinal);
    }

    private static string CultureInvariant(FormattableString value) =>
        value.ToString(System.Globalization.CultureInfo.InvariantCulture);

    /// <summary>
    /// 直接打印编辑器当前内容，弹出系统打印对话框。
    /// </summary>
    public void PrintDocument()
    {
        _webView.CoreWebView2?.ShowPrintUI(CoreWebView2PrintDialogKind.System);
    }

    private static (double Width, double Height) PaperSizeToInches(string name, bool landscape)
    {
        var (wMm, hMm) = name switch
        {
            "A3" => (297.0, 420.0),
            "A5" => (148.0, 210.0),
            "Letter" => (215.9, 279.4),
            "Legal" => (215.9, 355.6),
            "B4" => (250.0, 353.0),
            "B5" => (176.0, 250.0),
            _ => (210.0, 297.0),
        };
        var widthIn = (landscape ? hMm : wMm) / 25.4;
        var heightIn = (landscape ? wMm : hMm) / 25.4;
        return (widthIn, heightIn);
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _initializationCancellation?.Cancel();
        _readyTimeoutCancellation?.Cancel();
        foreach (var request in _snapshotRequests.Values)
        {
            request.TrySetCanceled();
        }
        _snapshotRequests.Clear();
        foreach (var request in _commandRequests.Values)
        {
            request.TrySetCanceled();
        }
        _commandRequests.Clear();
        foreach (var request in _selectionExportRequests.Values)
        {
            request.TrySetCanceled();
        }
        _selectionExportRequests.Clear();
        foreach (var request in _mermaidImageRequests.Values) request.TrySetCanceled();
        _mermaidImageRequests.Clear();
        foreach (var request in _exportRequests.Values)
        {
            request.TrySetCanceled();
        }
        _exportRequests.Clear();
        DetachCoreEvents();
    }

    private void ConfigureCoreWebView2()
    {
        var core = _webView.CoreWebView2;
        if (core is null)
        {
            throw new InvalidOperationException("CoreWebView2 was not created.");
        }

        core.Settings.AreDevToolsEnabled = false;
        core.Settings.AreDefaultContextMenusEnabled = false;
        core.Settings.IsStatusBarEnabled = false;
        core.Settings.AreBrowserAcceleratorKeysEnabled = false;
        // 关闭 WebView2 内置的 Ctrl+滚轮/快捷键缩放，统一由宿主通过 ZoomFactor 控制，
        // 保证状态栏与“设置缩放”菜单的数值始终一致。
        core.Settings.IsZoomControlEnabled = false;
        core.Settings.IsWebMessageEnabled = true;
        _webView.AllowExternalDrop = true;
        core.SetVirtualHostNameToFolderMapping(
            EditorHostName,
            _editorWebPath,
            CoreWebView2HostResourceAccessKind.DenyCors);
        core.AddWebResourceRequestedFilter(
            $"https://{AssetHostName}/*",
            CoreWebView2WebResourceContext.Image,
            CoreWebView2WebResourceRequestSourceKinds.Document);
        _webView.ZoomFactor = 1;
        _logger.Info(
            $"WebView2 runtime {core.Environment.BrowserVersionString}; editor protocol {EditorProtocol.Version}.");

        if (_eventsAttached)
        {
            return;
        }

        core.NavigationStarting += OnNavigationStarting;
        core.NavigationCompleted += OnNavigationCompleted;
        core.NewWindowRequested += OnNewWindowRequested;
        core.WebMessageReceived += OnWebMessageReceived;
        core.WebResourceRequested += OnAssetResourceRequested;
        core.ProcessFailed += OnProcessFailed;
        _eventsAttached = true;
    }

    /// <summary>
    /// 开发/便携运行常见错位:配置目录没有 index.html。依次探测配置目录同级的
    /// EditorWeb(即 exe 上级目录的 EditorWeb)与 exe 上三级目录的 EditorWeb
    /// (仓库布局),探测到即采用;都没有则原样返回配置目录,由 InitializeAsync
    /// 报出带路径的指引。目录只在这里决定一次,所以 _editorWebPath 与
    /// _editorUri 可以保持 readonly。
    /// </summary>
    internal static string ResolveEditorWebRoot(string editorWebPath, string appBaseDirectory, IAppLogger logger)
    {
        if (File.Exists(Path.Combine(editorWebPath, "index.html")))
        {
            return editorWebPath;
        }
        foreach (var candidate in new[]
        {
            // 配置目录本身名为 EditorWeb,它的同级目录要上两级才够得到。
            Path.GetFullPath(Path.Combine(editorWebPath, "..", "..", "EditorWeb")),
            Path.GetFullPath(Path.Combine(appBaseDirectory, "..", "..", "..", "EditorWeb")),
        })
        {
            if (File.Exists(Path.Combine(candidate, "index.html")))
            {
                logger.Info($"EditorWeb found at fallback path: {candidate}");
                return candidate;
            }
        }
        return editorWebPath;
    }

    private static Uri CreateVersionedEditorUri(string editorWebPath)
    {
        var indexPath = Path.Combine(editorWebPath, "index.html");
        var version = File.Exists(indexPath)
            ? File.GetLastWriteTimeUtc(indexPath).Ticks.ToString(System.Globalization.CultureInfo.InvariantCulture)
            : DateTime.UtcNow.Ticks.ToString(System.Globalization.CultureInfo.InvariantCulture);
        return new Uri($"https://{EditorHostName}/index.html?v={version}");
    }

    internal static string CreateDocumentCreatedScript(Color? startupBackground)
    {
        const string backgroundScript = """
            (() => {
              const style = document.createElement('style');
              style.id = 'markleaf-startup-background';
              style.textContent = 'html,body,#app{background:__BACKGROUND__ !important}';
              (document.head ?? document.documentElement).append(style);
              window.__markleafClearStartupBackground = () => style.remove();
            })();
            """;
        return "window.chrome.webview.hostPlatform = 'Windows';"
            + (startupBackground is null
                ? ""
                : backgroundScript.Replace("__BACKGROUND__", ColorTranslator.ToHtml(startupBackground.Value)));
    }

    private void DetachCoreEvents()
    {
        var core = _webView.CoreWebView2;
        if (!_eventsAttached || core is null)
        {
            return;
        }

        core.NavigationStarting -= OnNavigationStarting;
        core.NavigationCompleted -= OnNavigationCompleted;
        core.NewWindowRequested -= OnNewWindowRequested;
        core.WebMessageReceived -= OnWebMessageReceived;
        core.WebResourceRequested -= OnAssetResourceRequested;
        core.ProcessFailed -= OnProcessFailed;
        _eventsAttached = false;
    }

    private void OnAssetResourceRequested(object? sender, CoreWebView2WebResourceRequestedEventArgs eventArgs)
    {
        var core = _webView.CoreWebView2;
        if (core is null || !Uri.TryCreate(eventArgs.Request.Uri, UriKind.Absolute, out var uri))
        {
            return;
        }

        var encodedPath = uri.Query.StartsWith("?path=", StringComparison.Ordinal)
            ? uri.Query[6..]
            : string.Empty;
        string? path;
        try
        {
            path = ImageAssetService.ResolveLocalImagePath(
                Uri.UnescapeDataString(encodedPath),
                _lastDocumentPath);
        }
        catch (Exception exception) when (exception is ArgumentException or NotSupportedException or PathTooLongException or UriFormatException)
        {
            eventArgs.Response = core.Environment.CreateWebResourceResponse(
                Stream.Null, 404, "Not Found", "Content-Type: text/plain");
            return;
        }

        if (path is null || !ImageAssetService.IsSupportedImagePath(path) || !File.Exists(path))
        {
            eventArgs.Response = core.Environment.CreateWebResourceResponse(
                Stream.Null, 404, "Not Found", "Content-Type: text/plain");
            return;
        }

        try
        {
            var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            eventArgs.Response = core.Environment.CreateWebResourceResponse(
                stream,
                200,
                "OK",
                $"Content-Type: {GetImageContentType(path)}\r\nCache-Control: no-store");
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            _logger.Warning($"Could not serve editor image resource: {Path.GetFileName(path)}; {exception.Message}");
            eventArgs.Response = core.Environment.CreateWebResourceResponse(
                Stream.Null, 404, "Not Found", "Content-Type: text/plain");
        }
    }

    private static string GetImageContentType(string path)
    {
        return Path.GetExtension(path).ToLowerInvariant() switch
        {
            ".png" => "image/png",
            ".jpg" or ".jpeg" => "image/jpeg",
            ".gif" => "image/gif",
            ".webp" => "image/webp",
            ".bmp" => "image/bmp",
            _ => "application/octet-stream",
        };
    }

    private void OnNavigationStarting(object? sender, CoreWebView2NavigationStartingEventArgs eventArgs)
    {
        if (!IsAllowedEditorUri(eventArgs.Uri))
        {
            eventArgs.Cancel = true;
            _logger.Warning($"Blocked WebView2 navigation outside {EditorHostName}.");
            return;
        }

        if (State == EditorLifecycleState.Ready)
        {
            _session.TransitionTo(EditorLifecycleState.LoadingPage);
            _webView.Visible = false;
        }

        if (State == EditorLifecycleState.LoadingPage)
        {
            _session.TransitionTo(EditorLifecycleState.WaitingForEditorReady);
            ShowLoading(Loc.Get("editor.handshakeMessage"), Loc.Get("editor.handshakeDetail"));
            NotifyStateChanged();
        }
    }

    private void OnNavigationCompleted(object? sender, CoreWebView2NavigationCompletedEventArgs eventArgs)
    {
        if (!eventArgs.IsSuccess)
        {
            Fail(Loc.Format("editor.pageLoadFailed", eventArgs.WebErrorStatus), null);
        }
    }

    private void OnNewWindowRequested(object? sender, CoreWebView2NewWindowRequestedEventArgs eventArgs)
    {
        eventArgs.Handled = true;
        _logger.Warning("Blocked WebView2 new-window request.");
    }

    private void OnProcessFailed(object? sender, CoreWebView2ProcessFailedEventArgs eventArgs)
    {
        Fail(Loc.Format("editor.processCrashed", eventArgs.ProcessFailedKind), null);
    }

    private void OnWebMessageReceived(object? sender, CoreWebView2WebMessageReceivedEventArgs eventArgs)
    {
        if (!string.Equals(eventArgs.Source, $"https://{EditorHostName}/", StringComparison.OrdinalIgnoreCase)
            && !eventArgs.Source.StartsWith($"https://{EditorHostName}/", StringComparison.OrdinalIgnoreCase))
        {
            _logger.Warning("Rejected WebView2 message from an unexpected origin.");
            return;
        }

        if (!EditorProtocol.TryDeserializeEditorMessage(
                eventArgs.WebMessageAsJson,
                out var message,
                out var error)
            || message is null)
        {
            _logger.Warning($"Rejected editor protocol message: {error}");
            return;
        }

        if (!_session.Accept(message))
        {
            _logger.Warning($"Rejected stale or foreign editor message: {message.Type}.");
            return;
        }

        switch (message.Type)
        {
            case "ready":
                HandleEditorReady();
                break;
            case "documentLoaded":
                _documentLoaded = true;
                _logger.Info($"Editor document loaded at revision {message.Revision}.");
                NotifyStateChanged();
                DocumentLoaded?.Invoke(this, message);
                break;
            case "selectionChanged":
                SelectionChanged?.Invoke(
                    this,
                    new EditorSelectionChanged(
                        Guid.Parse(message.DocumentId),
                        message.Payload.GetProperty("from").GetInt32(),
                        message.Payload.GetProperty("to").GetInt32(),
                        message.Payload.TryGetProperty("sourceMode", out var selectionSourceMode)
                            && selectionSourceMode.ValueKind == JsonValueKind.True));
                break;
            case "dirtyChanged":
                DirtyChanged?.Invoke(this, message);
                break;
            case "commandStateChanged":
                CommandStateChanged?.Invoke(this, EditorCommandStatus.FromPayload(message.Payload));
                break;
            case "editorStatusChanged":
                EditorStatusChanged?.Invoke(this, EditorStatus.FromPayload(message.Payload));
                break;
            case "contextMenuRequested":
                ContextMenuRequested?.Invoke(
                    this,
                    new EditorContextMenuRequest(
                        message.Payload.GetProperty("clientX").GetDouble(),
                        message.Payload.GetProperty("clientY").GetDouble(),
                        message.Payload.TryGetProperty("menuHeight", out var menuHeight)
                            && menuHeight.ValueKind == System.Text.Json.JsonValueKind.Number
                            ? menuHeight.GetDouble()
                            : 0,
                        message.Payload.TryGetProperty("canStartFormatPainter", out var canStart)
                            && canStart.ValueKind == System.Text.Json.JsonValueKind.True,
                        message.Payload.TryGetProperty("formatPainterArmed", out var armed)
                            && armed.ValueKind == System.Text.Json.JsonValueKind.True,
                        message.Payload.TryGetProperty("readOnly", out var readOnly)
                            && readOnly.ValueKind == System.Text.Json.JsonValueKind.True,
                        message.Payload.TryGetProperty("sourceMode", out var sourceMode)
                            && sourceMode.ValueKind == System.Text.Json.JsonValueKind.True,
                        message.Payload.TryGetProperty("expandedSource", out var expandedSource)
                            && expandedSource.ValueKind == System.Text.Json.JsonValueKind.True,
                        message.Payload.TryGetProperty("outsideDocument", out var outsideDocument)
                            && outsideDocument.ValueKind == System.Text.Json.JsonValueKind.True,
                        message.Payload.TryGetProperty("menuSessionId", out var menuSessionId)
                            && menuSessionId.ValueKind == System.Text.Json.JsonValueKind.Number
                            && menuSessionId.TryGetInt64(out var sessionId) ? sessionId : null));
                break;
            case "blockMenuRequested":
                BlockMenuRequested?.Invoke(
                    this,
                    new EditorBlockMenuRequest(
                        message.Payload.GetProperty("clientX").GetDouble(),
                        message.Payload.GetProperty("clientY").GetDouble(),
                        message.Payload.GetProperty("position").GetInt32()));
                break;
            case "codeBlockLanguageRequested":
                CodeBlockLanguageRequested?.Invoke(
                    this,
                    new EditorCodeBlockLanguageRequest(
                        message.Payload.GetProperty("position").GetInt32(),
                        message.Payload.GetProperty("language").GetString() ?? string.Empty));
                break;
            case "copyCodeBlockRequested":
                CopyCodeBlockRequested?.Invoke(
                    this,
                    message.Payload.GetProperty("text").GetString() ?? string.Empty);
                break;
            case "mermaidEditRequested":
                MermaidEditRequested?.Invoke(this, EventArgs.Empty);
                break;
            case "findResult":
                var replaced = message.Payload.TryGetProperty("replaced", out var replacedElement)
                    && replacedElement.ValueKind == System.Text.Json.JsonValueKind.Number
                    ? replacedElement.GetInt32()
                    : (int?)null;
                FindResultReceived?.Invoke(
                    this,
                    new EditorFindResult(
                        message.Payload.GetProperty("current").GetInt32(),
                        message.Payload.GetProperty("total").GetInt32(),
                        replaced));
                break;
            case "outlineChanged":
                OutlineChanged?.Invoke(this, EditorOutline.FromPayload(message.Payload));
                break;
            case "outlineSelectionChanged":
                OutlineSelectionChanged?.Invoke(
                    this,
                    message.Payload.GetProperty("position").ValueKind == System.Text.Json.JsonValueKind.Null
                        ? null
                        : message.Payload.GetProperty("position").GetInt32());
                break;
            case "openLink":
                var url = message.Payload.GetProperty("url").GetString();
                if (!string.IsNullOrWhiteSpace(url))
                {
                    OpenLinkRequested?.Invoke(this, url);
                }
                break;
            case "dropFiles":
                var paths = eventArgs.AdditionalObjects
                    .OfType<CoreWebView2File>()
                    .Select(file => file.Path)
                    .Where(path => !string.IsNullOrWhiteSpace(path))
                    .Take(32)
                    .ToArray();
                if (paths.Length != message.Payload.GetProperty("count").GetInt32())
                {
                    _logger.Warning("Dropped-file message did not contain the expected WebView2 file objects.");
                    break;
                }
                FilesDropped?.Invoke(
                    this,
                    new DroppedFiles(
                        paths,
                        message.Payload.GetProperty("clientX").GetDouble(),
                        message.Payload.GetProperty("clientY").GetDouble()));
                break;
            case "pasteImage":
                PasteImageRequested?.Invoke(this, EventArgs.Empty);
                break;
            case "zoomWheel":
                ZoomWheelRequested?.Invoke(this, message.Payload.GetProperty("deltaY").GetDouble());
                break;
            case "unsafeEmphasisRequested":
                UnsafeEmphasisRequested?.Invoke(
                    this,
                    new UnsafeEmphasisRequest(
                        message.RequestId ?? string.Empty,
                        message.Payload.GetProperty("kind").GetString() ?? "bold"));
                break;
            case "footnoteDefinitionMissing":
                FootnoteDefinitionMissing?.Invoke(this, EventArgs.Empty);
                break;
            case "footnoteReferenceMissing":
                FootnoteReferenceMissing?.Invoke(this, EventArgs.Empty);
                break;
            case "codeFormatRequested":
                if (string.IsNullOrWhiteSpace(message.RequestId))
                {
                    _logger.Warning("Rejected codeFormatRequested without a request id.");
                    break;
                }

                CodeFormatRequested?.Invoke(
                    this,
                    new CodeFormatRequest(
                        message.RequestId,
                        message.Payload.GetProperty("code").GetString() ?? string.Empty,
                        message.Payload.GetProperty("language").GetString() ?? string.Empty,
                        message.Payload.TryGetProperty("startLine", out var formatStart)
                            && formatStart.ValueKind == JsonValueKind.Number
                            && formatStart.TryGetInt32(out var startLine)
                            && startLine >= 1
                            ? startLine
                            : null,
                        message.Payload.TryGetProperty("endLine", out var formatEnd)
                            && formatEnd.ValueKind == JsonValueKind.Number
                            && formatEnd.TryGetInt32(out var endLine)
                            && endLine >= 1
                            ? endLine
                            : null));
                break;
            case "snapshot":
                if (_session.CompleteRequest(message.RequestId, "snapshot"))
                {
                    if (message.RequestId is not null
                        && _snapshotRequests.TryGetValue(message.RequestId, out var completion)
                        && message.Payload.TryGetProperty("markdown", out var markdownElement))
                    {
                        var scrollTop = message.Payload.TryGetProperty("scrollTop", out var scrollElement)
                            && scrollElement.ValueKind == JsonValueKind.Number
                            && scrollElement.TryGetDouble(out var parsedScrollTop)
                            && double.IsFinite(parsedScrollTop)
                            && parsedScrollTop >= 0
                            ? parsedScrollTop
                            : 0;
                        var readingAnchor = message.Payload.TryGetProperty("readingAnchor", out var anchorElement)
                            && anchorElement.ValueKind == JsonValueKind.Object
                            ? ReadingAnchor.FromJson(anchorElement)
                            : null;
                        completion.TrySetResult(
                            new EditorSnapshot(markdownElement.GetString() ?? string.Empty, message.Revision, scrollTop, readingAnchor,
                                message.Payload.TryGetProperty("savedMarkdown", out var baseline) && baseline.ValueKind == JsonValueKind.String ? baseline.GetString() : null,
                                message.Payload.TryGetProperty("sourceMode", out var snapshotSourceMode) && snapshotSourceMode.ValueKind == JsonValueKind.True));
                    }
                    SnapshotReceived?.Invoke(this, message);
                }
                else
                {
                    _logger.Warning("Rejected unmatched editor snapshot response.");
                }
                break;
            case "commandResult":
                if (_session.CompleteRequest(message.RequestId, "commandResult")
                    && message.RequestId is not null
                    && _commandRequests.TryGetValue(message.RequestId, out var commandCompletion))
                {
                    var outcome = message.Payload.TryGetProperty("outcome", out var outcomeElement)
                        && outcomeElement.ValueKind == JsonValueKind.String
                        ? outcomeElement.GetString()
                        : null;
                    var commandError = message.Payload.TryGetProperty("error", out var errorElement)
                        && errorElement.ValueKind == JsonValueKind.String
                        ? errorElement.GetString()
                        : null;
                    commandCompletion.TrySetResult(new EditorCommandResult(
                        message.Payload.GetProperty("success").GetBoolean(),
                        outcome,
                        commandError));
                }
                else
                {
                    _logger.Warning("Rejected unmatched editor command response.");
                }
                break;
            case "mermaidImageExport":
                if (_session.CompleteRequest(message.RequestId, "mermaidImageExport")
                    && message.RequestId is not null && _mermaidImageRequests.TryGetValue(message.RequestId, out var imageCompletion))
                {
                    try { imageCompletion.TrySetResult(MermaidImageExportPayload.Parse(message.Payload)); }
                    catch (InvalidDataException exception) { imageCompletion.TrySetException(exception); }
                }
                break;
            case "selectionExport":
                if (_session.CompleteRequest(message.RequestId, "selectionExport")
                    && message.RequestId is not null
                    && _selectionExportRequests.TryGetValue(message.RequestId, out var exportCompletion))
                {
                    exportCompletion.TrySetResult(new EditorSelectionExport(
                        message.Payload.GetProperty("text").GetString() ?? string.Empty,
                        message.Payload.GetProperty("markdown").GetString() ?? string.Empty,
                        message.Payload.GetProperty("html").GetString() ?? string.Empty));
                }
                else
                {
                    _logger.Warning("Rejected unmatched editor selection export response.");
                }
                break;
            case "exportContent":
                if (_session.CompleteRequest(message.RequestId, "exportContent")
                    && message.RequestId is not null
                    && _exportRequests.TryGetValue(message.RequestId, out var exportContentCompletion))
                {
                    exportContentCompletion.TrySetResult(
                        message.Payload.GetProperty("html").GetString() ?? string.Empty);
                }
                else
                {
                    _logger.Warning("Rejected unmatched editor export content response.");
                }
                break;
            case "error":
                var frontendMessage = message.Payload.TryGetProperty("message", out var messageElement)
                    ? messageElement.GetString()
                    : null;
                _logger.Warning($"Editor frontend error: {frontendMessage ?? "unspecified"}.");
                break;
        }
    }

    private void HandleEditorReady()
    {
        if (State != EditorLifecycleState.WaitingForEditorReady)
        {
            return;
        }

        _session.TransitionTo(EditorLifecycleState.Ready);
        _readyTimeoutCancellation?.Cancel();
        _initializationTimer.Stop();
        _webView.Visible = true;
        _logger.Info($"Editor ready after {_initializationTimer.ElapsedMilliseconds} ms.");
        NotifyStateChanged();
        Ready?.Invoke(this, EventArgs.Empty);

        while (_readyActions.TryDequeue(out var action))
        {
            action();
        }

        if (_replayDocumentAfterNavigation && _lastDocumentId is { } documentId)
        {
            _replayDocumentAfterNavigation = false;
            _session.StartDocument(documentId, _lastDocumentRevision);
            Post("loadDocument", new
            {
                markdown = _lastDocumentMarkdown,
                readOnly = _lastDocumentReadOnly,
                initialDirty = _lastDocumentInitialDirty,
                savedMarkdown = _lastSavedMarkdown,
                sourceMode = _lastDocumentSourceMode,
                documentType = _lastDocumentType,
                documentPath = _lastDocumentPath,
                readingAnchor = _lastDocumentReadingAnchor?.ToPayload(),
            });
        }
    }

    /// <summary>
    /// 回传外部格式化结果，requestId 必须与 codeFormatRequested 一致。
    /// </summary>
    public void SendCodeFormatResult(
        string requestId,
        CodeFormatStatus status,
        string? code = null,
        string? message = null)
    {
        if (string.IsNullOrWhiteSpace(requestId))
        {
            return;
        }

        var payload = status switch
        {
            CodeFormatStatus.Formatted => (object)new { status = "formatted", code },
            CodeFormatStatus.Unchanged => new { status = "unchanged" },
            _ => new { status = "failed", message },
        };
        EnqueueOrRun(() => Post("codeFormatResult", payload, requestId));
    }

    private void EnqueueOrRun(Action action)
    {
        if (IsReady)
        {
            action();
            return;
        }

        _readyActions.Enqueue(action);
    }

    private void Post(string type, object? payload = null, string? requestId = null)
    {
        if (_hostMessageTransport is null && _webView.CoreWebView2 is null)
        {
            return;
        }

        var message = EditorProtocol.SerializeHostMessage(
                type,
                _session.DocumentId,
                _session.ConfirmedRevision,
                payload,
                requestId);
        if (_hostMessageTransport is not null) _hostMessageTransport(message);
        else _webView.CoreWebView2!.PostWebMessageAsJson(message);
    }

    private void Fail(string message, Exception? exception)
    {
        if (_failureShown)
        {
            return;
        }

        _failureShown = true;
        _readyTimeoutCancellation?.Cancel();
        if (State != EditorLifecycleState.Failed)
        {
            _session.TransitionTo(EditorLifecycleState.Failed);
        }

        _initializationTimer.Stop();
        _webView.Visible = false;
        _loadingView.Visible = true;
        _loadingView.ShowFailure(message);
        _logger.Error(message, exception);
        NotifyStateChanged();
    }

    private void ShowLoading(string title, string detail)
    {
        _loadingView.ShowLoading(title, detail);
    }

    private void NotifyStateChanged() => _stateChanged();

    private void BeginReadyTimeout()
    {
        _readyTimeoutCancellation?.Cancel();
        _readyTimeoutCancellation = new CancellationTokenSource();
        _ = WaitForReadyTimeoutAsync(_readyTimeoutCancellation.Token);
    }

    private async Task WaitForReadyTimeoutAsync(CancellationToken cancellationToken)
    {
        try
        {
            await Task.Delay(TimeSpan.FromSeconds(15), cancellationToken);
            if (State is EditorLifecycleState.LoadingPage or EditorLifecycleState.WaitingForEditorReady)
            {
                Fail(Loc.Get("editor.readyTimeout"), null);
            }
        }
        catch (OperationCanceledException)
        {
        }
    }

    private static bool IsAllowedEditorUri(string uri)
    {
        return Uri.TryCreate(uri, UriKind.Absolute, out var parsed)
            && parsed.Scheme == Uri.UriSchemeHttps
            && string.Equals(parsed.Host, EditorHostName, StringComparison.OrdinalIgnoreCase);
    }
}

internal sealed record DroppedFiles(IReadOnlyList<string> Paths, double ClientX, double ClientY);

internal sealed record EditorFindResult(int Current, int Total, int? Replaced);

internal sealed record CodeFormatRequest(
    string RequestId,
    string Code,
    string Language,
    int? StartLine,
    int? EndLine);

internal enum CodeFormatStatus
{
    Formatted,
    Unchanged,
    Failed,
}

