using System.Diagnostics;
using System.Reflection;
using System.Text.Json;
using MarkLeaf.App;
using MarkLeaf.Commands;
using MarkLeaf.Documents;
using MarkLeaf.Editor;
using MarkLeaf.Native;
using MarkLeaf.Services;
using MarkLeaf.Services.Logging;
using MarkLeaf.Services.OptionalFonts;
using MarkLeaf.Services.Recovery;
using MarkLeaf.Services.Settings;
using MarkLeaf.UI.Controls;
using MarkLeaf.UI.Dialogs;
using MarkLeaf.Services.Styles;
using MarkLeaf.Workspace;
using Microsoft.Web.WebView2.WinForms;

namespace MarkLeaf.UI;

internal sealed partial class MainForm : Form
{
    private readonly LaunchOptions _options;
    private readonly ApplicationPaths _paths;
    private readonly AppSettings _settings;
    private readonly ISettingsService _settingsService;
    private readonly bool _startupSettingsFileExisted;
    private readonly IAppLogger _logger;
    private readonly CommandRouter _commandRouter;
    private readonly ShortcutManager _shortcutManager;
    private readonly NativeMenuService _menuService;
    private readonly EditorSession _editorSession = new();
    private readonly DocumentFileService _documentFileService = new();
    private readonly ImageAssetService _imageAssetService;
    private readonly WorkspaceService _workspaceService = new();
    private WorkspaceMutationChannel? _workspaceMutationChannel;
    private SettingsChangeChannel? _settingsChangeChannel;
    private bool _documentBatchInProgress;
    private readonly WorkspaceTreeView _workspaceTree;
    private readonly WorkspaceDocumentListView _workspaceDocumentList;
    private Control _workspacePanelHost = default!;
    private Control _outlinePanelHost = default!;
    private Panel _sidebarPanel = default!;
    private TableLayoutPanel _sidebarLayout = default!;
    private Panel _sidebarContentHost = default!;
    private Panel _editorPanel = default!;
    private Panel _editorAreaPanel = default!;
    private Panel _workspaceContentPanel = default!;
    private EditorLoadingView _editorLoadingView = default!;
    private Guid? _pendingEditorRevealDocumentId;
    private IReadOnlyList<WorkspaceDocumentEntry> _workspaceDocuments = [];
    private readonly OutlineTreeView _outlineTree;
    private readonly SidebarTabBar _sidebarTabBar = new();
    private readonly SidebarSearchBar _sidebarSearchBar = new();
    private readonly SidebarTabBar _detachedOutlineTabBar = new();
    private readonly SidebarSearchBar _detachedOutlineSearchBar = new();
    private readonly OpenFolderPrompt _openFolderPrompt = new();
    private EditorHostController? _editorHost;
    private FindReplaceDialog? _findReplaceDialog;
    private WebView2? _webView;
    private WebViewMouseCaptureFilter? _webViewMouseCaptureFilter;
    private MarkdownDocument? _document;
    private readonly DocumentTabBar _documentTabBar = new();
    private readonly List<MarkdownDocument> _openDocuments = [];
    private int _activeDocumentIndex = -1;
    private bool _documentTabOperationInProgress;
    private bool _documentTabCloseOperationInProgress;
    private FileSystemWatcher? _documentWatcher;
    private FileSystemWatcher? _workspaceWatcher;
    private readonly RecoveryService _recoveryService;
    private readonly Services.CodeFormatting.ExternalCodeFormatterService _codeFormatterService;
    private HashSet<string>? _lastFormatterLanguages;
    private readonly List<MarkdownDocument> _closedTabHistory = new();
    private readonly System.Windows.Forms.Timer _recoveryTimer = new() { Interval = 30_000 };
    private readonly System.Windows.Forms.Timer _autoSaveTimer = new() { Interval = 500 };
    private readonly System.Windows.Forms.Timer _statusMessageTimer = new() { Interval = 5_000 };
    private readonly System.Windows.Forms.Timer _sidebarAnimationTimer = new() { Interval = 15 };
    private readonly System.Windows.Forms.Timer _outlineAnimationTimer = new() { Interval = 15 };
    private readonly WorkspaceChangeDebouncer _workspaceChangeDebouncer;
    private CancellationTokenSource? _workspaceLoadCancellation;
    private string? _workspaceRoot;
    private readonly System.Windows.Forms.Timer _externalChangeTimer = new() { Interval = 600 };
    private bool _documentOperationInProgress;
    private bool _closeApproved;
    private int _effectiveDpi;
    private readonly LiveSplitContainer _sidebarSplit;
    private LiveSplitContainer _outlineSplit = default!;
    private Panel _detachedOutlinePanel = default!;
    private Panel _detachedOutlineContentHost = default!;
    private TableLayoutPanel _detachedOutlineLayout = default!;
    private StatusStrip? _statusStrip;
    private Size _expandedWindowMinimumSize;
    private bool? _sidebarAnimationTargetCollapsed;
    private long _sidebarAnimationStartedAt;
    private int _sidebarAnimationStartWidth;
    private int _sidebarAnimationTargetWidth;
    private int _sidebarAnimationEditorWidth;
    private Rectangle _sidebarAnimationEditorBounds;
    private bool _sidebarAnimationPreservesEditorWidth;
    private Rectangle _sidebarAnimationStartBounds;
    private Rectangle _sidebarAnimationTargetBounds;
    private int _sidebarExpandedWidth;
    private int _sidebarExpandedWidthDip;
    private int _sidebarMinimumWidth;
    private int _sidebarMinimumWidthDip;
    private int _detachedOutlineWidth;
    private int _detachedOutlineMinimumWidth;
    private bool _outlineDetached;
    private bool? _outlineAnimationTargetDetached;
    private long _outlineAnimationStartedAt;
    private bool _outlineAnimationUsesWindowBounds;
    private int _outlineAnimationStartWidth;
    private int _outlineAnimationTargetWidth;
    private Rectangle _outlineAnimationStartBounds;
    private Rectangle _outlineAnimationTargetBounds;
    private readonly ToolStripButton _viewToggleButton = new("")
    {
        Font = new Font(SystemIconProvider.IconFontName, 10F, FontStyle.Regular, GraphicsUnit.Point),
        AutoSize = false,
    };
    private readonly ToolStripStatusLabel _statusLabel = new(Services.Loc.Get("statusBar.preparing"));
    private readonly ToolStripButton _characterCountButton = new(Loc.Format("statusBar.wordCount", 0))
    {
        DisplayStyle = ToolStripItemDisplayStyle.Text,
    };
    private readonly ToolStripStatusLabel _blockTypeLabel = new(Loc.Get("statusBar.blockType.paragraph"));
    private readonly ToolStripStatusLabel _positionLabel = new(Loc.Format("statusBar.position", 1, 1));
    private readonly ToolStripButton _encodingLabel = new("UTF-8")
    {
        DisplayStyle = ToolStripItemDisplayStyle.Text,
    };
    private readonly ToolStripButton _newLineLabel = new("CRLF")
    {
        DisplayStyle = ToolStripItemDisplayStyle.Text,
    };
    private readonly ToolStripButton _modeButton = new("</>")
    {
        DisplayStyle = ToolStripItemDisplayStyle.Text,
        AutoSize = false,
        TextAlign = ContentAlignment.MiddleCenter,
    };
    private readonly ToolStripButton _zoomLabel = new("100%")
    {
        DisplayStyle = ToolStripItemDisplayStyle.Text,
    };
    private SolidBrush _menuBgBrush = new(Color.White);
    private SolidBrush _menuHighlightBrush = new(Color.FromArgb(0xF0, 0xF0, 0xF0));
    private SolidBrush _menuSeparatorBrush = new(Color.FromArgb(0xE0, 0xE0, 0xE0));
    private SolidBrush _menuTextBrush = new(Color.Black);
    private SolidBrush _menuDisabledBrush = new(Color.FromArgb(0x6D, 0x6D, 0x6D));
    private Font? _menuBarTextFont;
    private int _menuBarItemHeight;
    private int _openMenuBarIndex = -1;
    private int _selfDrawnMenuRun;
    private Font _statusBarTextFont = new(
        SystemFonts.MessageBoxFont?.FontFamily ?? FontFamily.GenericSansSerif,
        8F,
        FontStyle.Bold,
        GraphicsUnit.Point);
    private bool _menuDarkMode;
    private bool _focusMode;
    private bool _editorFullScreen;
    private FormWindowState _windowStateBeforeEditorFullScreen;
    private Rectangle _boundsBeforeEditorFullScreen;
    private FormBorderStyle _borderStyleBeforeEditorFullScreen;
    private bool _editorFocusMode;
    private bool _editorTypewriterMode;
    private bool _sidebarVisibleBeforeFocus = true;
    private bool _outlineDetachedBeforeFocus;
    private bool _statusBarVisibleBeforeFocus = true;
    private bool _restoreDetachedOutlineAfterSidebarExpand;
    private bool _editorSmokeStarted;
    private bool _editorCommandSmokeStarted;
    private bool _documentSmokeStarted;
    private bool _commandLineExportStarted;
    private bool _commandLineExportCompleted;
    private EditorCommandStatus _editorCommandStatus = EditorCommandStatus.Empty;
    private EditorStatus _editorStatus = EditorStatus.Empty;
    private bool _workspaceListViewActive;
    private bool _sidebarActiveOutline;
    private bool _initialDocumentOpened;
    private WorkspaceDocumentSortOrder _workspaceDocumentSortOrder = WorkspaceDocumentSortOrder.ModifiedTimeDescending;
    private string _markdownStyle = "serif";
    private string _colorTheme = "white";
    private int _zoomPercent = 100;

    public MainForm(
        LaunchOptions options,
        ApplicationPaths paths,
        AppSettings settings,
        ISettingsService settingsService,
        IAppLogger logger,
        bool startupSettingsFileExisted = false)
    {
        // The constructor creates a fairly large control tree.  Defer layout
        // passes until all controls and event handlers are attached so the first
        // window paint is not delayed by repeated intermediate measurements.
        SuspendLayout();
        _options = options;
        _paths = paths;
        _settings = settings;
        _startupSettingsFileExisted = startupSettingsFileExisted;
        _markdownStyle = StyleService.TryGetStyle(settings.MarkdownStyle) is not null
            ? settings.MarkdownStyle
            : StyleService.DefaultStyleId;
        ColorThemeService.DefaultLightThemeId = settings.Appearance.DefaultLightThemeId;
        ColorThemeService.DefaultDarkThemeId = settings.Appearance.DefaultDarkThemeId;
        _colorTheme = ColorThemeService.TryGetTheme(settings.ColorTheme) is not null
            ? settings.ColorTheme
            : ColorThemeService.All.Count > 0 ? ColorThemeService.All[0].Id : "white";
        if (settings.Appearance.FollowSystemColorMode)
            _colorTheme = ColorThemeService.GetSystemDefaultThemeId();
        ColorThemeService.SetActiveTheme(_colorTheme);
        _zoomPercent = NearestZoom(settings.Appearance.ZoomPercent);
        _settingsService = settingsService;
        _logger = logger;
        var legacyDefaultImageDirectory = Path.Combine(_paths.DataDirectory, "Cache");
        if (string.IsNullOrWhiteSpace(_settings.Image.DefaultDirectory)
            || PathEquals(_settings.Image.DefaultDirectory, legacyDefaultImageDirectory))
        {
            _settings.Image.DefaultDirectory = _paths.DefaultImageDirectory;
        }
        _imageAssetService = new ImageAssetService(_paths.DefaultImageDirectory);
        _effectiveDpi = options.LayoutDpiOverride ?? DeviceDpi;
        var themeColors = ColorThemeService.GetActiveColors();
        var editorBg = themeColors.TryGetValue("bg-primary", out var bgColor)
            ? bgColor
            : SystemColors.Window;
        _editorPanel = new Panel
        {
            Dock = DockStyle.Fill,
            BackColor = editorBg,
        };
        _statusMessageTimer.Tick += (_, _) => ClearTemporaryStatusMessage();
        _sidebarAnimationTimer.Tick += OnSidebarAnimationTick;
        _outlineAnimationTimer.Tick += OnOutlineAnimationTick;
        _viewToggleButton.Width = this.ScaleForDpi(26);
        _viewToggleButton.Margin = new Padding(this.ScaleForDpi(1), 0, this.ScaleForDpi(2), 0);
        _modeButton.Width = _viewToggleButton.Width;
        _modeButton.Margin = new Padding(0, 0, this.ScaleForDpi(2), 0);
        _shortcutManager = new ShortcutManager(_settings.Shortcut);
        foreach (var conflict in _shortcutManager.LoadedConflicts)
            _logger.Warning($"Shortcut conflict: {conflict.Command} ({conflict.Conflict.Kind}, {conflict.Conflict.OtherCommand}); stored preference preserved.");
        _commandRouter = new CommandRouter(_shortcutManager, GetCommandState, ExecuteCommand);
        _menuService = new NativeMenuService(
            _commandRouter,
            _shortcutManager,
            GetRecentWorkspaces,
            GetRecentFiles,
            () => _markdownStyle,
            () => _zoomPercent,
            () => _colorTheme,
            () => _settings.Appearance.FollowSystemColorMode,
            () => _settings.Appearance.ShowMenuKeyboardShortcuts,
            () => _settings.Appearance.ShowMenuMnemonics,
            () => _settings.General.UiLanguage,
            () => _openDocuments
                .Select(document => new NativeMenuService.DocumentTabMenuEntry(
                    document.DisplayName,
                    document.FilePath,
                    document.IsDirty))
                .ToArray(),
            () => _activeDocumentIndex,
            line => _logger.Info(line));
        _shortcutManager.Changed += () =>
        {
            _menuService.RebuildMenu();
            SaveSettings();
        };
        _workspaceChangeDebouncer = new WorkspaceChangeDebouncer(
            TimeSpan.FromMilliseconds(500),
            QueueWorkspaceRefresh);
        _recoveryService = new RecoveryService(paths.RecoveryDirectory, logger);
        _codeFormatterService = new Services.CodeFormatting.ExternalCodeFormatterService(logger);
        _recoveryService.SnapshotSaved += (_, time) =>
            BeginInvoke(() => SetStatus(Loc.Format("status.snapshotSaved", $"{time.LocalDateTime:HH:mm:ss}")));
        _recoveryTimer.Tick += OnRecoveryTimerTick;
        _recoveryTimer.Interval = Math.Clamp(settings.File.SnapshotIntervalSeconds, 10, 300) * 1000;
        _autoSaveTimer.Tick += OnAutoSaveTimerTick;
        _workspaceTree = new WorkspaceTreeView();
        _workspaceDocumentList = new WorkspaceDocumentListView();
        _outlineTree = new OutlineTreeView();
        _outlineTree.ConfigureTypography(_effectiveDpi);
        _workspaceDocumentList.ConfigureTypography(_effectiveDpi);
        _workspaceTree.ConfigureTypography(_effectiveDpi);
        _documentTabBar.ConfigureTypography(_effectiveDpi);
        _openFolderPrompt.ConfigureTypography(_effectiveDpi);
        _documentTabBar.TabSelected += async (_, index) => await SwitchDocumentTabAsync(index);
        _documentTabBar.TabCloseRequested += async (_, index) => await CloseDocumentTabAsync(index);
        _documentTabBar.TabContextRequested += (_, request) => ShowDocumentTabContextMenu(request.Index, request.ScreenLocation);
        _documentTabBar.TabsReordered += (_, documents) => ReorderOpenDocuments(documents);
        _documentTabBar.TabDetached += (_, request) => DetachDocumentToNewWindow(request.Index, request.ScreenLocation);
        _documentTabBar.FullScreenMenuRequested += (_, location) => ShowFullScreenMainMenu(location);
        _documentTabBar.TopLevelMenuRequested += (_, request) =>
            ShowTopLevelMainMenu(request.MenuIndex, request.ScreenLocation);
        _documentTabBar.NewDocumentRequested += (_, _) => _ = NewDocumentAsync(NewDocumentKind.Markdown);

        Text = "MarkLeaf";
        ShowIcon = true;
        var iconPath = Path.Combine(AppContext.BaseDirectory, "Resources", "App", "App.ico");
        if (File.Exists(iconPath))
        {
            try { Icon = new Icon(iconPath); }
            catch { /* icon file may be malformed; title bar will use default */ }
        }
        StartPosition = FormStartPosition.Manual;
        AutoScaleMode = AutoScaleMode.Dpi;
        MinimumSize = new Size(900, 600);
        _expandedWindowMinimumSize = MinimumSize;
        Font = new Font("Segoe UI", 9F, FontStyle.Regular);
        if (_options.IsExportCommand)
        {
            ShowInTaskbar = false;
            Opacity = 0;
            Location = new Point(-32000, -32000);
        }

        var placement = WindowPlacementCalculator.Normalize(
            settings.MainWindow,
            _effectiveDpi,
            Screen.AllScreens
                .OrderByDescending(screen => screen.Primary)
                .Select(screen => new ScreenArea(
                    screen.WorkingArea.Left,
                    screen.WorkingArea.Top,
                    screen.WorkingArea.Width,
                    screen.WorkingArea.Height))
                .ToArray());

        // A detached document is a standalone window. Do not restore the
        // source window's workspace or sidebar state in the new process.
        if (_options.DocumentStatePath is not null || _options.IsolatedFileWindow)
        {
            placement.SidebarCollapsed = true;
            placement.OutlineDetached = false;
            placement.IsMaximized = false;
            if (_options.InitialWindowLeft is { } left)
                placement.Left = left;
            if (_options.InitialWindowTop is { } top)
                placement.Top = top;
            if (_options.InitialWindowWidth is { } width)
                placement.Width = width;
            if (_options.InitialWindowHeight is { } height)
                placement.Height = height;
        }

        if (placement.SidebarCollapsed)
        {
            MinimumSize = new Size(
                Math.Max(1, _expandedWindowMinimumSize.Width - placement.WorkspaceWidth - 1),
                _expandedWindowMinimumSize.Height);
        }
        Bounds = new Rectangle(placement.Left, placement.Top, placement.Width, placement.Height);

        _sidebarSplit = CreateSidebarSplit(placement.WorkspaceWidth, placement.OutlineWidth);

        Controls.Add(_sidebarSplit);
        _statusStrip = CreateStatusBar();
        _outlineSplit.Panel1.Controls.Add(_statusStrip);
        // Sidebar visibility is a window preference, independent of whether a
        // workspace or document is restored during startup.
        _sidebarSplit.Panel1Collapsed = placement.SidebarCollapsed;
        if (settings.MainWindow.OutlineDetached)
        {
            DetachOutlineSidebar(resizeWindow: false);
        }
        if (_options.DocumentStatePath is null
            && !_options.IsolatedFileWindow
            && (string.IsNullOrWhiteSpace(settings.Workspace.LastFolder)
            || !Directory.Exists(settings.Workspace.LastFolder)))
        {
            if (!_sidebarSplit.Panel1Collapsed)
                ShowNoWorkspacePlaceholder();
        }

        // 原生部分立即加载颜色主题，不等待编辑器就绪。
        ApplySidebarColors();
        ApplyWindowDarkMode(ColorThemeService.IsActiveThemeDark());

        Shown += (_, _) => _ = OnMainFormShownAsync(placement.IsMaximized);
        Activated += (_, _) => _editorHost?.SetWindowActive(true);
        Deactivate += (_, _) =>
        {
            if (_webView is not null
                && _webView.IsHandleCreated
                && (NativeMethods.GetCapture() == _webView.Handle
                    || NativeMethods.IsChild(_webView.Handle, NativeMethods.GetCapture())))
                NativeMethods.ReleaseCapture();
            _editorHost?.SetWindowActive(false);
        };
        FormClosing += OnMainFormClosing;
        Microsoft.Win32.SystemEvents.UserPreferenceChanged += OnSystemPreferenceChanged;
        DpiChanged += (_, args) =>
        {
            _menuService.CancelEditorContextMenu();
            if (_options.LayoutDpiOverride is null)
            {
                _effectiveDpi = args.DeviceDpiNew;
            }

            _logger.Info($"Main window DPI changed: {args.DeviceDpiOld} -> {args.DeviceDpiNew}.");
            // WinForms 在 WM_DPICHANGED 内先引发本事件、再按新旧 DPI 比例自动
            // 缩放控件边界；若在此同步重建尺寸，刚设置的值会被框架再乘一次
            // 比例（实测 144→96 后标签栏高度 35×96/144≈23px，菜单栏塌陷）。
            // 推迟到消息处理结束后重建，让这里的绝对尺寸最终生效。
            BeginInvoke(() =>
            {
                if (IsDisposed)
                {
                    return;
                }

                _sidebarTabBar.ConfigureTypography(_effectiveDpi);
                _sidebarSearchBar.ConfigureTypography(_effectiveDpi);
                _detachedOutlineTabBar.ConfigureTypography(_effectiveDpi);
                _detachedOutlineSearchBar.ConfigureTypography(_effectiveDpi);
                UpdateSidebarHeaderRowHeights();
                _workspaceTree.ConfigureTypography(_effectiveDpi);
                _workspaceDocumentList.ConfigureTypography(_effectiveDpi);
                _outlineTree.ConfigureTypography(_effectiveDpi);
                _documentTabBar.ConfigureTypography(_effectiveDpi);
                _openFolderPrompt.ConfigureTypography(_effectiveDpi);
                _searchResultsView.ConfigureTypography(_effectiveDpi);
                ConfigureStatusBarTypography(_effectiveDpi);
                ApplyDpiScaledChrome(_effectiveDpi);
                // 项高缓存失效,等下一次绘制按新项高重建菜单栏字号。
                _menuBarItemHeight = 0;
                ConfigureMenuBarTypography(_effectiveDpi);
            });
        };

        ResumeLayout(performLayout: false);
    }

    protected override void OnHandleCreated(EventArgs eventArgs)
    {
        base.OnHandleCreated(eventArgs);
        _workspaceMutationChannel ??= new WorkspaceMutationChannel(WorkspaceMutationChannel.CurrentIdentity, notice =>
        {
            if (IsDisposed || Disposing || !IsHandleCreated) return;
            try { BeginInvoke(() => ApplyPeerWorkspaceMutation(notice)); }
            catch (InvalidOperationException) { /* The window closed during dispatch. */ }
        });
        _settingsChangeChannel ??= new SettingsChangeChannel(SettingsChangeChannel.CurrentIdentity, notice =>
        {
            if (IsDisposed || Disposing || !IsHandleCreated) return;
            try { BeginInvoke(() => ApplyPeerSettings(notice)); }
            catch (InvalidOperationException) { /* The window closed during dispatch. */ }
        });
        ApplyMenuPresentation();
    }

    protected override void OnHandleDestroyed(EventArgs eventArgs)
    {
        _menuService.Detach();
        base.OnHandleDestroyed(eventArgs);
    }

    protected override void WndProc(ref Message message)
    {
        if (_menuService is null)
        {
            base.WndProc(ref message);
            return;
        }
        if (_menuService.HandleContextMenuMessage(ref message))
        {
            return;
        }
        if (TryOpenSelfDrawnMenuBarMenu(ref message))
        {
            return;
        }
        const int wmCommand = 0x0111;
        const int wmInitMenu = 0x0116;
        const int wmInitMenuPopup = 0x0117;
        if (_menuDarkMode && IsHandleCreated && !IsDisposed)
        {
            switch (message.Msg)
            {
                case MenuBarDarkMode.WmUahDrawMenu:
                    DrawMenuBarBackground(ref message);
                    return;
                case MenuBarDarkMode.WmUahDrawMenuItem:
                    DrawDarkMenuItem(ref message);
                    return;
                case MenuBarDarkMode.WmUahMeasureMenuItem:
                    MeasureDarkMenuItem(ref message);
                    return;
                case MenuBarDarkMode.WmNcPaint:
                case 0x0086: // WM_NCACTIVATE
                    base.WndProc(ref message);
                    OverpaintMenuSeparator();
                    return;
            }
        }

        if (message.Msg is wmInitMenu or wmInitMenuPopup)
        {
            _menuService.RefreshStates();
        }
        else if (message.Msg == wmCommand)
        {
            var commandId = unchecked((int)(message.WParam.ToInt64() & 0xffff));
            if (_menuService.TryGetStyleByCommandId((uint)commandId, out var styleId))
            {
                SetMarkdownStyle(styleId);
                return;
            }

            if (_menuService.TryGetZoomByCommandId((uint)commandId, out var zoomPercent))
            {
                SetZoomPercent(zoomPercent);
                return;
            }

            if (_menuService.TryGetColorThemeByCommandId((uint)commandId, out var colorThemeId))
            {
                if (!_settings.Appearance.FollowSystemColorMode)
                {
                    SetColorTheme(colorThemeId);
                }
                return;
            }

            if (_menuService.TryGetDocumentTabByCommandId((uint)commandId, out var documentTabIndex))
            {
                _ = SwitchDocumentTabAsync(documentTabIndex);
                return;
            }

            if (_commandRouter.TryExecuteById(commandId))
            {
                return;
            }
        }

        base.WndProc(ref message);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            _workspaceMutationChannel?.Dispose();
            _workspaceMutationChannel = null;
        _settingsChangeChannel?.Dispose();
        _settingsChangeChannel = null;
            StopWatchingDocument();
            StopWatchingWorkspace();
            _externalChangeTimer.Dispose();
            _sidebarAnimationTimer.Dispose();
            _outlineAnimationTimer.Dispose();
            _workspaceChangeDebouncer.Dispose();
            _recoveryTimer.Dispose();
            _autoSaveTimer.Dispose();
            _recoveryService.Dispose();
            _workspaceLoadCancellation?.Dispose();
            _menuService.Dispose();
            _editorHost?.Dispose();
            if (_findReplaceDialog is { IsDisposed: false })
            {
                _findReplaceDialog.Dispose();
            }
            _findReplaceDialog = null;
            _menuBgBrush.Dispose();
            _menuHighlightBrush.Dispose();
            _menuSeparatorBrush.Dispose();
            _menuTextBrush.Dispose();
            _menuDisabledBrush.Dispose();
            _menuBarTextFont?.Dispose();
            _menuBarTextFont = null;
            _statusBarTextFont.Dispose();
        }

        base.Dispose(disposing);
    }

    private async Task OnMainFormShownAsync(bool maximize)
    {
        var startupTimer = Stopwatch.StartNew();
        if (_options.IsExportCommand)
            _ = WatchCommandLineExportTimeoutAsync();
        await Task.Yield();
        if (maximize)
        {
            WindowState = FormWindowState.Maximized;
        }

        // 首次布局或最大化后按可用空间恢复目标宽度，不把临时限宽写回设置。
        if (!_sidebarSplit.Panel1Collapsed)
        {
            SetSplitterDistanceSafely(_sidebarSplit, _sidebarExpandedWidth, FixedPanel.Panel1);
        }

        TopMost = _settings.Appearance.TopMostWindow;
        ApplyWindowDarkMode(ColorThemeService.IsActiveThemeDark());

        _logger.Info($"Main window shown at DPI {_effectiveDpi}.");
        WriteWindowReport();

        if (!_options.IsExportCommand)
        {
            // 上次卸载时被占用的字体文件留到了现在：占用它们的是上一个进程的编辑器，已经退出
            OptionalFontInstaller.DeleteLeftoverFontFiles();
        }

        if (_editorHost is null)
        {
            CreateEditorHost();
            _logger.Info($"Startup: editor host created after {startupTimer.ElapsedMilliseconds} ms.");
        }

        var startupTasks = new List<Task>();
        if (_editorHost is not null)
        {
            startupTasks.Add(_editorHost.InitializeAsync());
        }
        startupTasks.Add(InitializeStartupContentAsync());
        await Task.WhenAll(startupTasks);
        _logger.Info($"Startup: editor and initial content ready after {startupTimer.ElapsedMilliseconds} ms.");

        if (!_options.IsExportCommand
            && !_options.IsolatedFileWindow
            && _options.DocumentStatePath is null)
        {
            PresentChangelogAfterUpdateIfNeeded();
        }

        if (!_options.IsExportCommand && _settings.General.AutoCheckForUpdates)
        {
            _ = CheckForUpdatesAsync(silent: true);
        }

        if (_options.DocumentStatePath is not null || _options.IsolatedFileWindow)
        {
            ShowNoWorkspacePlaceholder();
        }

        if (!string.IsNullOrWhiteSpace(_options.SmokeCommand))
        {
            BeginInvoke(RunSmokeCommand);
            return;
        }

        if (_options.AutoCloseMilliseconds is { } milliseconds)
        {
            var timer = new System.Windows.Forms.Timer { Interval = Math.Max(100, milliseconds) };
            timer.Tick += (_, _) =>
            {
                timer.Stop();
                timer.Dispose();
                Close();
            };
            timer.Start();
        }
    }

    private void PresentChangelogAfterUpdateIfNeeded()
    {
        var currentVersion = typeof(MainForm).Assembly
            .GetCustomAttribute<AssemblyInformationalVersionAttribute>()
            ?.InformationalVersion;
        if (string.IsNullOrWhiteSpace(currentVersion)) return;

        var shouldOpen = ChangelogLaunchPolicy.ShouldOpen(
            currentVersion,
            _settings.LastChangelogShownVersion,
            _startupSettingsFileExisted);
        _settings.LastChangelogShownVersion = currentVersion;
        SaveSettings();
        if (shouldOpen)
        {
            _ = ShowChangelogAsync();
        }
    }

    private async Task InitializeStartupContentAsync()
    {
        if (!string.IsNullOrWhiteSpace(_options.DocumentStatePath)
            && File.Exists(_options.DocumentStatePath))
        {
            await OpenTransferredDocumentAsync(_options.DocumentStatePath);
            return;
        }
        if (!string.IsNullOrWhiteSpace(_options.InitialDocumentPath))
        {
            _initialDocumentOpened = true;
            await OpenDocumentPathAsync(_options.InitialDocumentPath);
        }

        if (_options.IsolatedFileWindow)
            return;

        if (_settings.File.StartupAction == StartupAction.NewDocument)
        {
            return;
        }

        if (!string.IsNullOrWhiteSpace(_settings.Workspace.LastFolder)
            && Directory.Exists(_settings.Workspace.LastFolder))
        {
            await OpenWorkspaceAsync(_settings.Workspace.LastFolder);
        }

        if (_settings.File.StartupAction == StartupAction.OpenLastWorkspaceAndFiles
            && !_initialDocumentOpened)
        {
            foreach (var item in _settings.Workspace.OpenDocuments
                .Where(item => !string.IsNullOrWhiteSpace(item.Path) && File.Exists(item.Path)))
            {
                await OpenDocumentPathAsync(item.Path, readOnly: item.ReadOnly);
            }

            if (_openDocuments.Count > 0)
            {
                var activeIndex = Math.Clamp(_settings.Workspace.ActiveDocumentIndex, 0, _openDocuments.Count - 1);
                _activeDocumentIndex = -1;
                await SwitchDocumentTabAsync(activeIndex);
            }
            else if (!string.IsNullOrWhiteSpace(_settings.Workspace.LastFile)
                && File.Exists(_settings.Workspace.LastFile))
            {
                await OpenDocumentPathAsync(_settings.Workspace.LastFile, readOnly: _settings.Workspace.LastFileReadOnly);
            }
        }

    }

    private void RunSmokeCommand()
    {
        if (!Enum.TryParse<AppCommand>(_options.SmokeCommand, ignoreCase: true, out var command))
        {
            Environment.ExitCode = 2;
            Close();
            return;
        }

        var executed = _commandRouter.ExecuteIfEnabled(command);
        if (string.IsNullOrWhiteSpace(_options.CommandReportPath))
        {
            Close();
            return;
        }

        var report = new
        {
            Command = command.ToString(),
            Executed = executed,
            SidebarVisible = !_sidebarSplit.Panel1Collapsed,
            FocusMode = _focusMode,
            Status = _statusLabel.Text,
        };
        Directory.CreateDirectory(Path.GetDirectoryName(_options.CommandReportPath)!);
        File.WriteAllText(
            _options.CommandReportPath,
            JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true }));
        Close();
    }

    private void SetStatus(string text)
    {
        _statusMessageTimer.Stop();
        if (_settings.Appearance.StatusBar.CommandDisplayMode == StatusBarCommandDisplayMode.Hidden)
        {
            _statusLabel.Text = string.Empty;
            return;
        }

        _statusLabel.Text = text;
        if (_settings.Appearance.StatusBar.CommandDisplayMode == StatusBarCommandDisplayMode.Temporary)
        {
            _statusMessageTimer.Start();
        }
    }

    private void ClearTemporaryStatusMessage()
    {
        _statusMessageTimer.Stop();
        if (_settings.Appearance.StatusBar.CommandDisplayMode == StatusBarCommandDisplayMode.Temporary)
        {
            _statusLabel.Text = string.Empty;
        }
    }

    private void WriteWindowReport()
    {
        if (string.IsNullOrWhiteSpace(_options.WindowReportPath))
        {
            return;
        }

        var reportPath = _options.WindowReportPath;
        Directory.CreateDirectory(Path.GetDirectoryName(reportPath)!);
        var report = new
        {
            Bounds.Left,
            Bounds.Top,
            Bounds.Width,
            Bounds.Height,
            EffectiveDpi = _effectiveDpi,
            WorkspaceWidth = _sidebarSplit.SplitterDistance,
            OutlineWidth = _outlineDetached ? _detachedOutlineWidth : 0,
            OutlineDetached = _outlineDetached,
            WindowState = WindowState.ToString(),
        };
        File.WriteAllText(reportPath, JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true }));
    }
}

internal sealed class SolidStatusBarRenderer : ToolStripProfessionalRenderer
{
    public Color BorderColor { get; set; } = Color.FromArgb(0xE0, 0xE0, 0xE0);

    protected override void OnRenderToolStripBackground(ToolStripRenderEventArgs e)
    {
        using var brush = new SolidBrush(e.ToolStrip.BackColor);
        e.Graphics.FillRectangle(brush, e.AffectedBounds);
    }

    protected override void OnRenderToolStripBorder(ToolStripRenderEventArgs e)
    {
        using var brush = new SolidBrush(BorderColor);
        e.Graphics.FillRectangle(brush, 0, 0, e.ToolStrip.ClientSize.Width, 1);
    }
}
