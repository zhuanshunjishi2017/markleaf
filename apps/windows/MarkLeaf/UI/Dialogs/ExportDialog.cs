using MarkLeaf.Native;
using MarkLeaf.Services;
using MarkLeaf.Services.Settings;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Controls;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace MarkLeaf.UI.Dialogs;

internal enum ExportDialogMode
{
    Pdf,
    Html,
    Image,
}

internal sealed class ExportDialog : Form
{
    private readonly PreferencesTabBar _tabBar = new(["PDF", "HTML", Loc.Get("export.imageTab")],
        [SystemIconProvider.PdfIcon, SystemIconProvider.HtmlIcon, SystemIconProvider.ImageIcon]);

    private readonly Panel _contentPanel = new()
    {
        Dock = DockStyle.Fill,
        AutoScroll = true,
        Margin = Padding.Empty,
        BackColor = DialogColors.Primary,
    };

    private readonly ComboBox _pageSize = new()
    { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly RadioButton _portrait = new()
    { Text = Loc.Get("export.portrait"), AutoSize = true, Padding = new Padding(0, 0, 24, 0), FlatStyle = FlatStyle.System };

    private readonly RadioButton _landscape = new()
    { Text = Loc.Get("export.landscape"), AutoSize = true, FlatStyle = FlatStyle.System };

    private readonly ComboBox _marginPreset = new()
    { DropDownStyle = ComboBoxStyle.DropDownList };

    private float _marginTop;
    private float _marginBottom;
    private float _marginLeft;
    private float _marginRight;

    private readonly Label _marginLabel = new()
    { AutoSize = false, TextAlign = ContentAlignment.MiddleLeft };

    private readonly Button _customMarginButton = new()
    { Text = Loc.Get("export.customMargin"), FlatStyle = FlatStyle.System };

    private readonly ComboBox _pdfHeaderPreset = new()
    { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly ComboBox _pdfFooterPreset = new()
    { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly Button _customPdfHeaderFooterButton = new()
    { Text = Loc.Get("export.customHeaderFooter"), FlatStyle = FlatStyle.System };

    private string _pdfHeaderCustom = "";

    private string _pdfFooterCustom = "";

    private readonly TextBox _webTitle = new();
    private readonly TextBox _htmlHeader = new()
    { Multiline = true, AcceptsReturn = true };

    private readonly TextBox _htmlFooter = new()
    { Multiline = true, AcceptsReturn = true };

    private readonly ComboBox _pdfStyle = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly ComboBox _htmlStyle = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly ComboBox _pdfColorScheme = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly ComboBox _htmlColorScheme = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly ComboBox _imageStyle = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly ComboBox _imageColorScheme = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly NumericUpDown _imageMaxHeight = new()
    { Minimum = 1000, Maximum = 30000, Increment = 1000, Value = 12000, ThousandsSeparator = true };

    private readonly NumericUpDown _imageContentWidth = new()
    { Minimum = 320, Maximum = 4000, Increment = 20, Value = 1200, ThousandsSeparator = true };

    private readonly ComboBox _imageScale = new() { DropDownStyle = ComboBoxStyle.DropDownList };

    private readonly RadioButton _imageFormatPng = new()
    { Text = "PNG", AutoSize = true, Checked = true, FlatStyle = FlatStyle.System };

    private readonly RadioButton _imageFormatJpeg = new()
    { Text = "JPG", AutoSize = true, FlatStyle = FlatStyle.System };

    private readonly TrackBar _imageJpegQuality = new()
    {
        Minimum = 1,
        Maximum = 100,
        TickFrequency = 10,
        SmallChange = 1,
        LargeChange = 10,
        Value = 90,
        AutoSize = false,
    };

    private readonly Label _imageJpegQualityValue = new()
    {
        Text = "90",
        AutoSize = false,
        TextAlign = ContentAlignment.MiddleRight,
    };

    private readonly CheckBox _keepTablesTogether = new()
    {
        Text = Loc.Get("export.keepTablesTogether"),
        AutoSize = true,
        FlatStyle = FlatStyle.System,
    };

    private readonly CheckBox _keepHeadingsWithNextBlock = new()
    {
        Text = Loc.Get("export.keepHeadingsWithNextBlock"),
        AutoSize = true,
        FlatStyle = FlatStyle.System,
    };

    private readonly Button _exportButton = new()
    { Text = Loc.Get("export.ok"), FlatStyle = FlatStyle.System };

    private readonly Button _cancelButton = new()
    { Text = Loc.Get("common.cancel"), FlatStyle = FlatStyle.System };

    private readonly Button _lastSettingsButton = new()
    { Text = Loc.Get("export.lastSettings"), AutoSize = true, FlatStyle = FlatStyle.System };

    private readonly Func<ExportOptions> _lastSettingsOptionsProvider;
    private ExportOptions? _confirmedOptions;

    private readonly string _defaultFileName;

    private readonly Func<ExportOptions, Task<byte[]>> _generatePdfAsync;

    private readonly Func<ExportOptions, Task<string>> _generateHtmlAsync;

    private readonly string _webView2UserDataDirectory;

    private WebView2 _previewView = new()
    { Dock = DockStyle.Fill, DefaultBackgroundColor = DialogColors.Primary };
    private WebView2 _pendingPreviewView = new()
    { Dock = DockStyle.Fill, DefaultBackgroundColor = DialogColors.Primary };
    private readonly CancellationTokenSource _previewLifetime = new();
    private string? _activePreviewFilePath;
    private string? _pendingPreviewFilePath;

    private readonly Label _loadingLabel = new()
    {
        Dock = DockStyle.Fill,
        TextAlign = ContentAlignment.MiddleCenter,
        Text = Loc.Get("export.previewLoading"),
        BackColor = DialogColors.Primary,
        ForeColor = SystemColors.GrayText,
    };

    private readonly System.Windows.Forms.Timer _previewSettingsTimer = new()
    { Interval = 600 };

    private ExportOptions? _lastPreviewOptions;

    private bool _previewRefreshInProgress;

    private string? _previewDir;

    private bool _previewInitialized;
    private bool _hasPreviewDisplayed;

    private string? _outputPath;

    private string? _exportedPath;

    private Control[] _tabContents = [];

    private static readonly (string LabelKey, float Top, float Bottom, float Left, float Right)[] MarginPresets =
    [
        ("export.marginNormal", 25.4f, 25.4f, 31.7f, 31.7f),
        ("export.marginNarrow", 12.7f, 12.7f, 12.7f, 12.7f),
        ("export.marginWide", 50.8f, 50.8f, 50.8f, 50.8f),
        ("export.marginCustom", 16f, 16f, 16f, 16f),
    ];

    private const string HeaderFooterNone = "none";
    private const string HeaderFooterTitleLeft = "title-left";
    private const string HeaderFooterPageCenter = "page-center";
    private const string HeaderFooterPageRight = "page-right";
    private const string HeaderFooterPageTotalCenter = "page-total-center";
    private const string HeaderFooterCustom = "custom";

    private static readonly (string Id, string LabelKey)[] HeaderFooterPresets =
    [
        (HeaderFooterNone, "export.headerFooterNone"),
        (HeaderFooterTitleLeft, "export.headerFooterTitleLeft"),
        (HeaderFooterPageCenter, "export.headerFooterPageCenter"),
        (HeaderFooterPageRight, "export.headerFooterPageRight"),
        (HeaderFooterPageTotalCenter, "export.headerFooterPageTotalCenter"),
        (HeaderFooterCustom, "export.headerFooterCustom"),
    ];

    private readonly IReadOnlyList<(string Id, string DisplayName)> _styles;

    public ExportDialog(
        string documentFileName,
        string defaultFileName,
        string currentStyle,
        IReadOnlyList<(string Id, string DisplayName)> styles,
        string webView2UserDataDirectory,
        Func<ExportOptions, Task<byte[]>> generatePdfAsync,
        Func<ExportOptions, Task<string>> generateHtmlAsync,
        ExportDialogMode initialMode = ExportDialogMode.Pdf,
        ExportSettings? savedSettings = null,
        Func<ExportOptions>? lastSettingsOptionsProvider = null)
    {
        _styles = styles;
        _defaultFileName = defaultFileName;
        _webView2UserDataDirectory = webView2UserDataDirectory;
        _generatePdfAsync = generatePdfAsync;
        _generateHtmlAsync = generateHtmlAsync;
        var initialStyleIndex = Math.Max(0, IndexOfStyle(currentStyle));
        Text = Loc.Format("export.title", documentFileName);
        BackColor = DialogColors.Primary;
        AutoScaleMode = AutoScaleMode.Dpi;
        FormBorderStyle = FormBorderStyle.Sizable;
        StartPosition = FormStartPosition.CenterParent;
        MaximizeBox = false;
        MinimizeBox = false;
        ShowInTaskbar = false;
        Size = new Size(this.ScaleForDpi(920), this.ScaleForDpi(720));
        MinimumSize = new Size(this.ScaleForDpi(720), this.ScaleForDpi(560));
        var iconPath = Path.Combine(AppContext.BaseDirectory, "Resources", "App", "fileicon.ico");
        if (File.Exists(iconPath))
        {
            try { Icon = new Icon(iconPath); }
            catch { /* icon file may be malformed; title bar will use default */ }
        }

        ApplyDpiSizes();
        BuildPdfTab(initialStyleIndex);
        BuildHtmlTab(initialStyleIndex);
        BuildImageTab(initialStyleIndex);
        PopulateColorSchemes();
        ApplySavedSettings(savedSettings);
        TrackCommittedSelection(_pageSize);
        TrackCommittedSelection(_marginPreset);
        TrackCommittedSelection(_pdfHeaderPreset);
        TrackCommittedSelection(_pdfFooterPreset);
        TrackCommittedSelection(_pdfStyle);
        TrackCommittedSelection(_pdfColorScheme);
        TrackCommittedSelection(_htmlStyle);
        TrackCommittedSelection(_htmlColorScheme);
        TrackCommittedSelection(_imageStyle);
        TrackCommittedSelection(_imageColorScheme);
        TrackCommittedSelection(_imageScale);

        _tabBar.Margin = Padding.Empty;
        _tabContents = [BuildPdfContent(), BuildHtmlContent(), BuildImageContent()];
        _contentPanel.Controls.Add(_tabContents[0]);
        _tabBar.TabChanged += async (_, index) =>
        {
            SwitchTabPage(index);
            await RefreshPreviewAsync();
        };
        _tabBar.SelectedIndex = initialMode switch
        {
            ExportDialogMode.Html => 1,
            ExportDialogMode.Image => 2,
            _ => 0,
        };
        var initialOptions = BuildOptions();
        _lastSettingsOptionsProvider = lastSettingsOptionsProvider ?? (() => initialOptions);

        _exportButton.Click += OnExportClick;
        _cancelButton.Click += (_, _) => { DialogResult = DialogResult.Cancel; Close(); };
        _lastSettingsButton.Click += (_, _) => ConfirmExport(_lastSettingsOptionsProvider());
        _previewSettingsTimer.Tick += OnPreviewSettingsTimerTick;

        var buttons = new FlowLayoutPanel
        {
            FlowDirection = FlowDirection.RightToLeft,
            Height = this.ScaleForDpi(26),
            AutoSize = true,
            AutoSizeMode = AutoSizeMode.GrowAndShrink,
            Anchor = AnchorStyles.Right,
            Margin = new Padding(this.ScaleForDpi(23), this.ScaleForDpi(11), this.ScaleForDpi(23), 0),
            BackColor = DialogColors.Primary,
        };
        buttons.Controls.Add(_cancelButton);
        buttons.Controls.Add(_exportButton);
        buttons.Controls.Add(_lastSettingsButton);
        buttons.WrapContents = true;
        buttons.MaximumSize = new Size(this.ScaleForDpi(274), 0);

        var layout = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            Margin = Padding.Empty,
            Padding = new Padding(0, 0, 0, this.ScaleForDpi(23)),
            BackColor = DialogColors.Primary,
            ColumnCount = 2,
            RowCount = 3,
        };
        layout.Paint += PaintLeftPanelBottomBorderExtension;
        layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        layout.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 1));
        layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));

        layout.Controls.Add(_tabBar, 0, 0);
        layout.Controls.Add(_contentPanel, 0, 1);
        layout.Controls.Add(buttons, 0, 2);
        var rightBorder = new Panel
        {
            Dock = DockStyle.Fill,
            Margin = Padding.Empty,
            BackColor = GetLeftPanelBorderColor(),
        };
        layout.Controls.Add(rightBorder, 1, 0);
        layout.SetRowSpan(rightBorder, 3);

        var mainLayout = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            Margin = Padding.Empty,
            ColumnCount = 2,
            RowCount = 1,
            Padding = Padding.Empty,
            BackColor = DialogColors.Primary,
        };
        mainLayout.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, this.ScaleForDpi(320)));
        mainLayout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        var previewPanel = new Panel { Dock = DockStyle.Fill, Margin = Padding.Empty, BackColor = DialogColors.Primary };
        previewPanel.Controls.Add(_pendingPreviewView);
        previewPanel.Controls.Add(_previewView);
        _previewView.BringToFront();
        previewPanel.Controls.Add(_loadingLabel);
        _loadingLabel.BringToFront();

        mainLayout.Controls.Add(layout, 0, 0);
        mainLayout.Controls.Add(previewPanel, 1, 0);

        Controls.Add(mainLayout);

        AcceptButton = _exportButton;
        CancelButton = _cancelButton;

        ApplyTheme();
        Shown += async (_, _) =>
        {
            await InitializePreviewAsync();
            if (IsDisposed) return;
            await RefreshPreviewAsync();
            if (IsDisposed) return;
            _previewSettingsTimer.Start();
        };
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        // Apply native chrome before the first visible frame, rather than in Shown.
        DarkModeService.SetWindowDarkTitleBar(this);
    }

    private void ApplyTheme()
    {
        var colors = ColorThemeService.GetActiveColors();
        var foreground = colors.GetValueOrDefault("text-primary", SystemColors.ControlText);
        DarkModeService.ApplyDialogDarkMode(this, DialogColors.Primary, foreground);
        // Inactive pages are not children of the form until selected.
        foreach (var page in _tabContents)
            DarkModeService.ApplyDialogDarkMode(page, DialogColors.Primary, foreground);
        foreach (var radio in new[] { _portrait, _landscape, _imageFormatPng, _imageFormatJpeg })
        {
            radio.FlatStyle = FlatStyle.Standard;
            radio.UseVisualStyleBackColor = false;
        }
        _previewView.DefaultBackgroundColor = DialogColors.Primary;
        _pendingPreviewView.DefaultBackgroundColor = DialogColors.Primary;
        _tabBar.ApplyThemeColors(colors);
    }

    private static Color GetLeftPanelBorderColor()
    {
        var colors = ColorThemeService.GetActiveColors();
        return colors.TryGetValue("bg-selected-hover", out var bgSelectedHover)
            ? bgSelectedHover
            : SystemColors.ControlLight;
    }

    private static void PaintLeftPanelBottomBorderExtension(object? sender, PaintEventArgs eventArgs)
    {
        if (sender is not Control control)
        {
            return;
        }

        var bottomInset = control.Padding.Bottom;
        if (bottomInset <= 0)
        {
            return;
        }

        using var pen = new Pen(GetLeftPanelBorderColor(), 1);
        var x = control.ClientSize.Width - 1;
        var y1 = Math.Max(0, control.ClientSize.Height - bottomInset);
        eventArgs.Graphics.DrawLine(pen, x, y1, x, control.ClientSize.Height);
    }

    private void PopulateColorSchemes()
    {
        var activeThemeIndex = 0;
        var allThemes = ColorThemeService.All;
        for (var i = 0; i < allThemes.Count; i++)
        {
            var displayName = allThemes[i].DisplayName;
            _pdfColorScheme.Items.Add(displayName);
            _htmlColorScheme.Items.Add(displayName);
            _imageColorScheme.Items.Add(displayName);
            if (string.Equals(allThemes[i].Id, ColorThemeService.ActiveThemeId, StringComparison.Ordinal))
                activeThemeIndex = i;
        }
        _pdfColorScheme.SelectedIndex = activeThemeIndex;
        _htmlColorScheme.SelectedIndex = activeThemeIndex;
        _imageColorScheme.SelectedIndex = activeThemeIndex;
    }

    private void ApplySavedSettings(ExportSettings? savedSettings)
    {
        if (savedSettings is null)
        {
            return;
        }

        SelectComboItem(_pageSize, NormalizePaperSize(savedSettings.PaperSize));
        _landscape.Checked = savedSettings.Landscape;
        _portrait.Checked = !savedSettings.Landscape;
        ApplySavedMargins(
            NormalizeMargin(savedSettings.MarginTop, 25.4f),
            NormalizeMargin(savedSettings.MarginBottom, 25.4f),
            NormalizeMargin(savedSettings.MarginLeft, 31.7f),
            NormalizeMargin(savedSettings.MarginRight, 31.7f));

        _pdfHeaderCustom = savedSettings.PdfHeaderCustom ?? "";
        _pdfFooterCustom = savedSettings.PdfFooterCustom ?? "";
        SelectHeaderFooterPreset(_pdfHeaderPreset, savedSettings.PdfHeaderPreset, _pdfHeaderCustom);
        SelectHeaderFooterPreset(_pdfFooterPreset, savedSettings.PdfFooterPreset, _pdfFooterCustom);

        _htmlHeader.Text = savedSettings.HtmlHeader ?? "";
        _htmlFooter.Text = savedSettings.HtmlFooter ?? "";
        _keepTablesTogether.Checked = savedSettings.KeepTablesTogether;
        _keepHeadingsWithNextBlock.Checked = savedSettings.KeepHeadingsWithNextBlock;
        _imageMaxHeight.Value = Math.Clamp(savedSettings.ImageMaxHeight, 1000, 30000);
        _imageContentWidth.Value = Math.Clamp(savedSettings.ImageContentWidth, 320, 4000);
        SelectComboItem(_imageScale, $"{Math.Clamp(savedSettings.ImageScale, 1f, 4f):0.#}x");
        _imageFormatJpeg.Checked = string.Equals(
            savedSettings.ImageFormat, "jpg", StringComparison.OrdinalIgnoreCase);
        _imageFormatPng.Checked = !_imageFormatJpeg.Checked;
        _imageJpegQuality.Value = Math.Clamp(savedSettings.ImageJpegQuality, 1, 100);
        UpdateImageJpegQualityState();
    }

    private void ApplySavedMargins(float top, float bottom, float left, float right)
    {
        _marginTop = top;
        _marginBottom = bottom;
        _marginLeft = left;
        _marginRight = right;

        var presetIndex = IndexOfMarginPreset(top, bottom, left, right);
        _marginPreset.SelectedIndex = presetIndex;
        UpdateMarginLabel();
    }

    private static int IndexOfMarginPreset(float top, float bottom, float left, float right)
    {
        for (var i = 0; i < MarginPresets.Length - 1; i++)
        {
            var p = MarginPresets[i];
            if (SameMargin(top, p.Top)
                && SameMargin(bottom, p.Bottom)
                && SameMargin(left, p.Left)
                && SameMargin(right, p.Right))
            {
                return i;
            }
        }

        return 3;
    }

    private static bool SameMargin(float left, float right) => Math.Abs(left - right) < 0.05f;

    private static float NormalizeMargin(float margin, float fallback) =>
        float.IsFinite(margin) && margin >= 0f && margin <= 1000f ? margin : fallback;

    private static string NormalizePaperSize(string? paperSize)
    {
        string[] valid = ["A4", "A3", "A5", "Letter", "Legal", "B4", "B5"];
        return valid.Contains(paperSize, StringComparer.Ordinal) ? paperSize! : "A4";
    }

    private static void SelectComboItem(ComboBox combo, string value)
    {
        for (var i = 0; i < combo.Items.Count; i++)
        {
            if (combo.Items[i] is string item && string.Equals(item, value, StringComparison.Ordinal))
            {
                combo.SelectedIndex = i;
                return;
            }
        }
    }

    private static int IndexOfColorTheme(string? colorThemeId)
    {
        if (!string.IsNullOrWhiteSpace(colorThemeId))
        {
            for (var i = 0; i < ColorThemeService.All.Count; i++)
            {
                if (string.Equals(ColorThemeService.All[i].Id, colorThemeId, StringComparison.Ordinal))
                    return i;
            }
        }

        for (var i = 0; i < ColorThemeService.All.Count; i++)
        {
            if (string.Equals(ColorThemeService.All[i].Id, ColorThemeService.ActiveThemeId, StringComparison.Ordinal))
                return i;
        }

        return 0;
    }

    private void SwitchTabPage(int index)
    {
        if (index < 0 || index >= _tabContents.Length) return;
        _contentPanel.Controls.Clear();
        _contentPanel.Controls.Add(_tabContents[index]);
    }

    public ExportOptions? Options => _confirmedOptions;

    public string? ExportedPath => _exportedPath;

    private ExportOptions BuildOptions()
    {
        var isPdf = _tabBar.SelectedIndex == 0;
        var isImage = _tabBar.SelectedIndex == 2;
        var colorThemeId = GetSelectedColorThemeId(
            isPdf ? _pdfColorScheme : isImage ? _imageColorScheme : _htmlColorScheme);
        var pdfHeader = ResolvePdfHeaderFooter(_pdfHeaderPreset, _pdfHeaderCustom);
        var pdfFooter = ResolvePdfHeaderFooter(_pdfFooterPreset, _pdfFooterCustom);
        return new ExportOptions(
            Format: isPdf ? "pdf" : isImage ? "image" : "html",
            PaperSize: (string)_pageSize.SelectedItem!,
            Landscape: _landscape.Checked,
            MarginTop: _marginTop,
            MarginBottom: _marginBottom,
            MarginLeft: _marginLeft,
            MarginRight: _marginRight,
            HtmlHeader: isPdf || isImage ? "" : _htmlHeader.Text,
            HtmlFooter: isPdf || isImage ? "" : _htmlFooter.Text,
            PdfHeaderText: isPdf ? pdfHeader.Text : "",
            PdfHeaderAlignment: isPdf ? pdfHeader.Alignment : "",
            PdfFooterText: isPdf ? pdfFooter.Text : "",
            PdfFooterAlignment: isPdf ? pdfFooter.Alignment : "",
            PdfHeaderPreset: GetSelectedHeaderFooterPreset(_pdfHeaderPreset),
            PdfFooterPreset: GetSelectedHeaderFooterPreset(_pdfFooterPreset),
            PdfHeaderCustom: _pdfHeaderCustom,
            PdfFooterCustom: _pdfFooterCustom,
            Style: MapExportStyle((string)(isPdf ? _pdfStyle : isImage ? _imageStyle : _htmlStyle).SelectedItem!),
            ColorScheme: colorThemeId,
            KeepTablesTogether: _keepTablesTogether.Checked,
            KeepHeadingsWithNextBlock: _keepHeadingsWithNextBlock.Checked,
            ImageMaxHeight: (int)_imageMaxHeight.Value,
            ImageContentWidth: (int)_imageContentWidth.Value,
            ImageScale: ParseImageScale(),
            ImageFormat: _imageFormatJpeg.Checked ? "jpg" : "png",
            ImageJpegQuality: _imageJpegQuality.Value,
            OutputPath: _outputPath ?? "",
            WebTitle: isPdf || isImage ? "" : _webTitle.Text.Trim());
    }

    private static string GetSelectedColorThemeId(ComboBox combo)
    {
        return combo.SelectedIndex >= 0 && combo.SelectedIndex < ColorThemeService.All.Count
            ? ColorThemeService.All[combo.SelectedIndex].Id
            : ColorThemeService.ActiveThemeId;
    }

    private void OnExportClick(object? sender, EventArgs eventArgs)
    {
        ConfirmExport(BuildOptions());
    }

    private void ConfirmExport(ExportOptions options)
    {
        var isPdf = options.Format == "pdf";
        var isImage = options.Format == "image";
        var imageExtension = options.ImageFormat;
        var extension = isPdf ? "pdf" : isImage ? imageExtension : "html";
        var filter = isPdf
            ? $"{Loc.Get("export.pdf")}|*.pdf"
            : isImage
                ? (imageExtension == "jpg"
                    ? $"{Loc.Get("export.jpeg")}|*.jpg;*.jpeg"
                    : $"{Loc.Get("export.png")}|*.png")
                : $"{Loc.Get("export.html")}|*.html";
        using var dialog = new SaveFileDialog
        {
            Filter = filter,
            RestoreDirectory = true,
            FileName = $"{_defaultFileName}.{extension}",
        };

        if (dialog.ShowDialog(this) != DialogResult.OK)
        {
            return;
        }

        _outputPath = dialog.FileName;
        _confirmedOptions = options with { OutputPath = _outputPath };

        // A changed setting may still be awaiting automatic preview generation.
        // Only reuse a PDF when it matches the confirmed settings exactly.
        var previewPath = isPdf && !_previewRefreshInProgress && _lastPreviewOptions == options
            ? _activePreviewFilePath : null;
        if (previewPath is not null && File.Exists(previewPath))
        {
            try
            {
                File.Copy(previewPath, _outputPath, overwrite: true);
                _exportedPath = _outputPath;
            }
            catch
            {
                _exportedPath = null;
            }
        }

        DialogResult = DialogResult.OK;
        Close();
    }

    private async Task InitializePreviewAsync()
    {
        if (_previewInitialized) return;

        _previewDir = Path.Combine(Path.GetTempPath(), $"markleaf-preview-{Guid.NewGuid():N}");
        Directory.CreateDirectory(_previewDir);

        try
        {
            var environment = await CoreWebView2Environment.CreateAsync(
                userDataFolder: _webView2UserDataDirectory);
            foreach (var view in new[] { _previewView, _pendingPreviewView })
            {
                var controllerOptions = environment.CreateCoreWebView2ControllerOptions();
                // PDF viewer chrome follows the application, not the exported
                // page's color scheme or the OS. Keep it off the editor profile.
                controllerOptions.ProfileName = "ExportPreview";
                controllerOptions.DefaultBackgroundColor = DialogColors.Primary;
                await view.EnsureCoreWebView2Async(environment, controllerOptions);
                if (IsDisposed) return;
                view.CoreWebView2.Profile.PreferredColorScheme = ColorThemeService.IsActiveThemeDark()
                    ? CoreWebView2PreferredColorScheme.Dark : CoreWebView2PreferredColorScheme.Light;
                view.CoreWebView2.Settings.AreDefaultContextMenusEnabled = false;
                view.CoreWebView2.SetVirtualHostNameToFolderMapping(
                    "preview.local", _previewDir, CoreWebView2HostResourceAccessKind.DenyCors);
            }
            _previewInitialized = true;
        }
        catch
        {
            // Preview initialization failures should not block export.
        }
    }

    private async void OnPreviewSettingsTimerTick(object? sender, EventArgs e)
    {
        if (_previewRefreshInProgress
            || !_previewInitialized
            || _previewView.CoreWebView2 is null
            || _previewDir is null
            || IsExportComboBoxOpen())
        {
            return;
        }

        ExportOptions currentOptions;
        try
        {
            currentOptions = BuildOptions();
        }
        catch
        {
            return;
        }

        if (!PreviewNeedsRefresh(currentOptions))
        {
            return;
        }

        await RefreshPreviewAsync(currentOptions);
    }

    private bool PreviewNeedsRefresh(ExportOptions currentOptions)
    {
        if (_lastPreviewOptions is null)
        {
            return true;
        }

        if (_tabBar.SelectedIndex == 2 && currentOptions.Format == "image")
        {
            // 图像标签中只有会改变 HTML 排版或渲染结果的设置需要自动更新预览。
            // 最大高度、输出倍率、格式和 JPEG 质量只影响最终截图文件。
            return _lastPreviewOptions.Format != "image"
                || _lastPreviewOptions.ImageContentWidth != currentOptions.ImageContentWidth
                || _lastPreviewOptions.Style != currentOptions.Style
                || _lastPreviewOptions.ColorScheme != currentOptions.ColorScheme;
        }

        return _lastPreviewOptions != currentOptions;
    }

    private bool IsExportComboBoxOpen()
    {
        return _pageSize.DroppedDown
            || _marginPreset.DroppedDown
            || _pdfHeaderPreset.DroppedDown
            || _pdfFooterPreset.DroppedDown
            || _pdfStyle.DroppedDown
            || _pdfColorScheme.DroppedDown
            || _htmlStyle.DroppedDown
            || _htmlColorScheme.DroppedDown
            || _imageStyle.DroppedDown
            || _imageColorScheme.DroppedDown
            || _imageScale.DroppedDown;
    }

    private static void TrackCommittedSelection(ComboBox combo)
    {
        var selectedIndexBeforeDropDown = -1;
        var selectionCommitted = false;

        combo.DropDown += (_, _) =>
        {
            selectedIndexBeforeDropDown = combo.SelectedIndex;
            selectionCommitted = false;
        };
        combo.SelectionChangeCommitted += (_, _) => selectionCommitted = true;
        combo.DropDownClosed += (_, _) =>
        {
            if (!selectionCommitted && combo.SelectedIndex != selectedIndexBeforeDropDown)
            {
                combo.SelectedIndex = selectedIndexBeforeDropDown;
            }
        };
    }

    private async Task RefreshPreviewAsync()
    {
        if (_previewRefreshInProgress)
        {
            return;
        }

        ExportOptions options;
        try
        {
            options = BuildOptions();
        }
        catch
        {
            return;
        }

        await RefreshPreviewAsync(options);
    }

    private async Task RefreshPreviewAsync(ExportOptions options)
    {
        if (_previewRefreshInProgress || IsDisposed || !_previewInitialized || _previewView.CoreWebView2 is null || _previewDir is null)
        {
            return;
        }

        _previewRefreshInProgress = true;
        try
        {
            if (options.Format == "pdf")
            {
                var pdfBytes = await _generatePdfAsync(options);
                if (IsDisposed || _previewDir is null || pdfBytes.Length == 0) return;

                // Never rewrite a PDF still being read by the visible viewer.
                var fileName = $"preview-{Guid.NewGuid():N}.pdf";
                var pdfPath = Path.Combine(_previewDir, fileName);
                await File.WriteAllBytesAsync(pdfPath, pdfBytes);
                await PresentPreviewAsync($"https://preview.local/{fileName}#toolbar=0&navpanes=0", options, pdfPath);
                return;
            }

            var html = await _generateHtmlAsync(options);
            if (IsDisposed || _previewDir is null || string.IsNullOrEmpty(html)) return;

            if (options.Format == "html" && options.WebTitle.Length == 0)
            {
                var match = System.Text.RegularExpressions.Regex.Match(html, "<title>([^<]*)</title>");
                if (match.Success)
                {
                    _webTitle.PlaceholderText = System.Net.WebUtility.HtmlDecode(match.Groups[1].Value);
                    if (!_webTitle.Focused && _webTitle.Text.Length == 0) _webTitle.Text = _webTitle.PlaceholderText;
                }
            }
            html = html.Replace(
                "</style>",
                "html, body { scrollbar-width: none !important; -ms-overflow-style: none !important; } html::-webkit-scrollbar, body::-webkit-scrollbar, *::-webkit-scrollbar { display: none !important; width: 0 !important; height: 0 !important; }\n</style>",
                StringComparison.Ordinal);

            var htmlFileName = $"preview-{Guid.NewGuid():N}.html";
            var htmlPath = Path.Combine(_previewDir, htmlFileName);
            await File.WriteAllTextAsync(htmlPath, html, System.Text.Encoding.UTF8);
            await PresentPreviewAsync($"https://preview.local/{htmlFileName}", options, htmlPath);
        }
        catch
        {
            // Keep the last successfully painted preview on failure.
            if (!IsDisposed && !_hasPreviewDisplayed)
                _loadingLabel.Text = Loc.Get("export.previewFailed");
        }
        finally
        {
            _previewRefreshInProgress = false;
        }
    }

    private async Task PresentPreviewAsync(string uri, ExportOptions options, string filePath)
    {
        var view = _pendingPreviewView;
        var core = view.CoreWebView2;
        var token = _previewLifetime.Token;
        var completed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        ulong? navigationId = null;
        void Starting(object? sender, CoreWebView2NavigationStartingEventArgs e)
        {
            if (e.Uri == uri) navigationId = e.NavigationId;
        }
        void Completed(object? sender, CoreWebView2NavigationCompletedEventArgs e)
        {
            if (e.NavigationId != navigationId) return;
            if (e.IsSuccess) completed.TrySetResult();
            else completed.TrySetException(new IOException($"Preview navigation failed: {e.WebErrorStatus}"));
        }
        core.NavigationStarting += Starting;
        core.NavigationCompleted += Completed;
        try
        {
            core.Navigate(uri);
            await completed.Task.WaitAsync(TimeSpan.FromSeconds(15), token);
            // NavigationCompleted precedes the PDF plug-in's first painted page.
            // Capture actual compositor frames while this view remains behind the
            // previous preview; expose it only after page content is present.
            // White is a valid page for light export themes (including an
            // empty document). Dark exports must first paint their dark page.
            var theme = ColorThemeService.TryGetTheme(options.ColorScheme);
            var allowBlankPage = theme?.IsDark != true;
            Color? pageBackground = theme?.Colors.TryGetValue("bg-primary", out var background) == true
                ? background : null;
            var deadline = DateTime.UtcNow.AddSeconds(15);
            var paintedFrames = 0;
            while (DateTime.UtcNow < deadline)
            {
                token.ThrowIfCancellationRequested();
                using var stream = new MemoryStream();
                await core.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png, stream);
                stream.Position = 0;
                using var frame = new Bitmap(stream);
                paintedFrames = ExportPreviewFramePolicy.IsPainted(frame, allowBlankPage, pageBackground) ? paintedFrames + 1 : 0;
                if (paintedFrames >= 2) break;
                await Task.Delay(50, token);
            }
            if (paintedFrames < 2) throw new TimeoutException("Preview did not paint a page");
            token.ThrowIfCancellationRequested();
            view.BringToFront();
            (_previewView, _pendingPreviewView) = (view, _previewView);
            _hasPreviewDisplayed = true;
            _loadingLabel.Visible = false;
            _lastPreviewOptions = options;
            var retiredFile = _pendingPreviewFilePath;
            _pendingPreviewFilePath = _activePreviewFilePath;
            _activePreviewFilePath = filePath;
            if (retiredFile is not null)
            {
                try { File.Delete(retiredFile); } catch (IOException) { }
            }
        }
        finally
        {
            if (!view.IsDisposed)
            {
                core.NavigationStarting -= Starting;
                core.NavigationCompleted -= Completed;
            }
        }
    }

    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        _previewSettingsTimer.Stop();
        _previewSettingsTimer.Dispose();
        _previewLifetime.Cancel();
        base.OnFormClosed(e);
        if (_previewDir is not null)
        {
            try { Directory.Delete(_previewDir, recursive: true); } catch { }
            _previewDir = null;
        }
    }

    private void BuildPdfTab(int styleIndex)
    {
        _pageSize.Items.AddRange(["A4", "A3", "A5", "Letter", "Legal", "B4", "B5"]);
        _pageSize.SelectedIndex = 0;
        _portrait.Checked = true;

        foreach (var (labelKey, _, _, _, _) in MarginPresets)
            _marginPreset.Items.Add(Loc.Get(labelKey));
        _marginPreset.SelectedIndex = 0;
        _marginPreset.SelectionChangeCommitted += (_, _) =>
        {
            if (_marginPreset.SelectedIndex != 3) ApplyMargins(_marginPreset.SelectedIndex);
        };
        _customMarginButton.Click += (_, _) => OpenCustomMarginDialog();
        ApplyMargins(0);

        InitHeaderFooterPreset(_pdfHeaderPreset);
        InitHeaderFooterPreset(_pdfFooterPreset);
        _customPdfHeaderFooterButton.Click += (_, _) => OpenPdfHeaderFooterDialog();

        InitCombo(_pdfStyle, StyleDisplayNames(), styleIndex);
    }

    private Control BuildPdfContent()
    {
        var panel = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            ColumnCount = 2,
            Padding = new Padding(0, this.ScaleForDpi(11), 0, this.ScaleForDpi(7)),
        };
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, this.ScaleForDpi(86)));
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));

        panel.Controls.Add(CategoryLabel(Loc.Get("export.paper.label")), 0, 0);
        panel.Controls.Add(BuildPdfMiscSection(), 1, 0);

        panel.Controls.Add(CategoryGap(), 0, 1);
        panel.Controls.Add(CategoryGap(), 1, 1);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.margins.label")), 0, 2);
        panel.Controls.Add(BuildMarginSection(), 1, 2);

        panel.Controls.Add(CategoryGap(), 0, 3);
        panel.Controls.Add(CategoryGap(), 1, 3);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.headerFooter.label")), 0, 4);
        panel.Controls.Add(BuildPdfHeaderFooterSection(), 1, 4);

        panel.Controls.Add(CategoryGap(), 0, 5);
        panel.Controls.Add(CategoryGap(), 1, 5);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.style.label")), 0, 6);
        panel.Controls.Add(_pdfStyle, 1, 6);

        panel.Controls.Add(CategoryGap(), 0, 7);
        panel.Controls.Add(CategoryGap(), 1, 7);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.colorScheme.label")), 0, 8);
        panel.Controls.Add(_pdfColorScheme, 1, 8);

        panel.Controls.Add(CategoryGap(), 0, 9);
        panel.Controls.Add(CategoryGap(), 1, 9);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.pageBehavior.label")), 0, 10);
        panel.Controls.Add(_keepTablesTogether, 1, 10);

        panel.Controls.Add(_keepHeadingsWithNextBlock, 1, 11);

        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 0, 11);
        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 0, 12);
        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 1, 12);

        return panel;
    }

    private Control BuildPdfMiscSection()
    {
        var grid = new TableLayoutPanel { ColumnCount = 1, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink };
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));

        grid.Controls.Add(_pageSize, 0, 0);

        var ori = new FlowLayoutPanel { AutoSize = true };
        ori.Controls.Add(_portrait);
        ori.Controls.Add(_landscape);
        grid.Controls.Add(ori, 0, 1);

        return grid;
    }

    private Control BuildMarginSection()
    {
        var mg = new TableLayoutPanel { ColumnCount = 1, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink };
        mg.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        mg.Controls.Add(_marginPreset, 0, 0);
        mg.Controls.Add(_marginLabel, 0, 1);
        mg.Controls.Add(_customMarginButton, 0, 2);

        return mg;
    }

    private Control BuildPdfHeaderFooterSection()
    {
        var grid = new TableLayoutPanel
        {
            ColumnCount = 2,
            AutoSize = true,
            AutoSizeMode = AutoSizeMode.GrowAndShrink,
        };
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));

        grid.Controls.Add(NewInlineLabel(Loc.Get("export.header")), 0, 0);
        grid.Controls.Add(_pdfHeaderPreset, 0, 1);
        grid.Controls.Add(NewInlineLabel(Loc.Get("export.footer")), 0, 2);
        grid.Controls.Add(_pdfFooterPreset, 0, 3);
        grid.Controls.Add(_customPdfHeaderFooterButton, 0, 4);

        return grid;
    }

    private void BuildHtmlTab(int styleIndex)
    {
        _htmlHeader.PlaceholderText = Loc.Get("export.headerPlaceholder");
        _htmlFooter.PlaceholderText = Loc.Get("export.footerPlaceholder");
        InitCombo(_htmlStyle, StyleDisplayNames(), styleIndex);
    }

    private void BuildImageTab(int styleIndex)
    {
        InitCombo(_imageStyle, StyleDisplayNames(), styleIndex);
        InitCombo(_imageScale, ["1x", "1.5x", "2x", "3x", "4x"], 2);
        _imageFormatPng.CheckedChanged += (_, _) =>
            UpdateImageJpegQualityState();
        _imageFormatJpeg.CheckedChanged += (_, _) =>
            UpdateImageJpegQualityState();
        _imageJpegQuality.ValueChanged += (_, _) =>
            _imageJpegQualityValue.Text = _imageJpegQuality.Value.ToString();
        UpdateImageJpegQualityState();
    }

    private Control BuildHtmlContent()
    {
        var panel = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            ColumnCount = 2,
            Padding = new Padding(0, this.ScaleForDpi(11), 0, this.ScaleForDpi(7)),
        };
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, this.ScaleForDpi(86)));
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));

        var titleRow = new FlowLayoutPanel { AutoSize = true, WrapContents = false, Margin = Padding.Empty };
        var reset = new Button { Text = "↺", AccessibleName = Loc.Get("export.resetTitle"), Width = this.ScaleForDpi(28) };
        reset.Click += (_, _) => _webTitle.Text = _webTitle.PlaceholderText;
        titleRow.Controls.Add(_webTitle);
        titleRow.Controls.Add(reset);
        panel.Controls.Add(CategoryLabel(Loc.Get("export.webTitle")), 0, 0);
        panel.Controls.Add(titleRow, 1, 0);
        panel.Controls.Add(CategoryGap(), 0, 1);
        panel.Controls.Add(CategoryGap(), 1, 1);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.htmlHeader")), 0, 2);
        panel.Controls.Add(_htmlHeader, 1, 2);

        panel.Controls.Add(CategoryGap(), 0, 3);
        panel.Controls.Add(CategoryGap(), 1, 3);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.htmlFooter")), 0, 4);
        panel.Controls.Add(_htmlFooter, 1, 4);

        panel.Controls.Add(CategoryGap(), 0, 5);
        panel.Controls.Add(CategoryGap(), 1, 5);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.style.label")), 0, 6);
        panel.Controls.Add(_htmlStyle, 1, 6);

        panel.Controls.Add(CategoryGap(), 0, 7);
        panel.Controls.Add(CategoryGap(), 1, 7);

        panel.Controls.Add(CategoryLabel(Loc.Get("export.colorScheme.label")), 0, 8);
        panel.Controls.Add(_htmlColorScheme, 1, 8);

        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 0, 9);
        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 1, 9);

        return panel;
    }

    private Control BuildImageContent()
    {
        var panel = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            ColumnCount = 2,
            Padding = new Padding(0, this.ScaleForDpi(11), 0, this.ScaleForDpi(7)),
        };
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, this.ScaleForDpi(110)));
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));

        AddImageSettingRowWithHint(panel, 0, "export.imageMaxHeight", _imageMaxHeight, "export.imageMaxHeightHint");
        AddImageSettingRow(panel, 3, "export.imageContentWidth", _imageContentWidth);
        AddImageSettingRow(panel, 5, "export.imageScale", _imageScale);
        var formatPanel = new FlowLayoutPanel
        {
            AutoSize = true,
            AutoSizeMode = AutoSizeMode.GrowAndShrink,
            FlowDirection = FlowDirection.LeftToRight,
            WrapContents = false,
            Margin = Padding.Empty,
        };
        formatPanel.Controls.Add(_imageFormatPng);
        formatPanel.Controls.Add(_imageFormatJpeg);
        AddImageSettingRow(panel, 7, "export.imageFormat", formatPanel);
        var qualityPanel = new TableLayoutPanel
        {
            AutoSize = true,
            AutoSizeMode = AutoSizeMode.GrowAndShrink,
            ColumnCount = 2,
            Margin = Padding.Empty,
        };
        qualityPanel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, this.ScaleForDpi(90)));
        qualityPanel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, this.ScaleForDpi(36)));
        qualityPanel.Controls.Add(_imageJpegQuality, 0, 0);
        qualityPanel.Controls.Add(_imageJpegQualityValue, 1, 0);
        AddImageSettingRow(panel, 9, "export.imageJpegQuality", qualityPanel);
        AddImageSettingRow(panel, 11, "export.style.label", _imageStyle);
        AddImageSettingRow(panel, 13, "export.colorScheme.label", _imageColorScheme);

        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 0, 15);
        panel.Controls.Add(new Panel { Dock = DockStyle.Fill }, 1, 15);
        return panel;
    }

    private void AddImageSettingRow(TableLayoutPanel panel, int row, string labelKey, Control control)
    {
        panel.Controls.Add(CategoryLabel(Loc.Get(labelKey)), 0, row);
        panel.Controls.Add(control, 1, row);
        panel.Controls.Add(CategoryGap(), 0, row + 1);
        panel.Controls.Add(CategoryGap(), 1, row + 1);
    }

    private void AddImageSettingRowWithHint(
        TableLayoutPanel panel,
        int row,
        string labelKey,
        Control control,
        string hintKey)
    {
        panel.Controls.Add(CategoryLabel(Loc.Get(labelKey)), 0, row);
        panel.Controls.Add(control, 1, row);
        panel.Controls.Add(new Label
        {
            Text = Loc.Get(hintKey),
            AutoSize = true,
            MaximumSize = new Size(this.ScaleForDpi(280), 0),
            ForeColor = SystemColors.GrayText,
            Font = new Font(SystemFonts.MessageBoxFont!.FontFamily, 8F, FontStyle.Regular),
            Margin = new Padding(0, this.ScaleForDpi(2), 0, 0),
        }, 1, row + 1);
        panel.Controls.Add(CategoryGap(), 0, row + 2);
        panel.Controls.Add(CategoryGap(), 1, row + 2);
    }

    private float ParseImageScale()
    {
        var text = _imageScale.SelectedItem as string ?? "2x";
        return float.TryParse(text.TrimEnd('x'),
            System.Globalization.NumberStyles.Float,
            System.Globalization.CultureInfo.InvariantCulture,
            out var value)
            ? Math.Clamp(value, 1f, 4f)
            : 2f;
    }

    private void UpdateImageJpegQualityState()
    {
        var enabled = _imageFormatJpeg.Checked;
        _imageJpegQuality.Enabled = enabled;
        _imageJpegQualityValue.Enabled = enabled;
        _imageJpegQualityValue.Text = _imageJpegQuality.Value.ToString();
    }

    private Label CategoryLabel(string text)
    {
        return new Label
        {
            Text = text,
            AutoSize = true,
            TextAlign = ContentAlignment.MiddleLeft,
            ForeColor = SystemColors.GrayText,
            Font = new Font(SystemFonts.MessageBoxFont!.FontFamily, 8F, FontStyle.Bold),
            Margin = new Padding(this.ScaleForDpi(11), this.ScaleForDpi(6), 0, 0),
        };
    }

    private Control CategoryGap() => new Panel { Height = this.ScaleGapForDpi(), Width = 0, Dock = DockStyle.None };

    private string MapExportStyle(string label)
    {
        foreach (var (id, displayName) in _styles)
        {
            if (displayName == label) return id;
        }

        return "serif";
    }

    private string[] StyleDisplayNames()
    {
        return _styles.Select(s => s.DisplayName).ToArray();
    }

    private int IndexOfStyle(string styleId)
    {
        for (var i = 0; i < _styles.Count; i++)
        {
            if (_styles[i].Id == styleId) return i;
        }

        return 0;
    }

    private static void InitCombo(ComboBox combo, string[] items, int selected)
    {
        combo.Items.Clear();
        combo.Items.AddRange(items);
        combo.SelectedIndex = selected;
    }

    private void ApplyDpiSizes()
    {
        _contentPanel.Padding = new Padding(
            this.ScaleForDpi(23), this.ScaleForDpi(15), this.ScaleForDpi(23), this.ScaleForDpi(6));

        _marginPreset.Width = this.ScaleForDpi(135);

        _customMarginButton.Width = this.ScaleForDpi(120);
        _customMarginButton.Height = this.ScaleForDpi(24);
        _customPdfHeaderFooterButton.Width = _customMarginButton.Width;
        _customPdfHeaderFooterButton.Height = this.ScaleForDpi(24);
        _marginLabel.Width = this.ScaleForDpi(160);
        _marginLabel.Height = this.ScaleForDpi(36);

        var htmlW = this.ScaleForDpi(150);
        var htmlH = this.ScaleForDpi(60);
        _webTitle.Width = htmlW - this.ScaleForDpi(34);
        _htmlHeader.Width = htmlW;
        _htmlHeader.Height = htmlH;
        _htmlFooter.Width = htmlW;
        _htmlFooter.Height = htmlH;

        var comboW = this.ScaleForDpi(135);
        _pdfStyle.Width = comboW;
        _htmlStyle.Width = comboW;
        _imageStyle.Width = comboW;
        _pdfColorScheme.Width = comboW;
        _htmlColorScheme.Width = comboW;
        _imageColorScheme.Width = comboW;
        _imageScale.Width = comboW;
        _imageMaxHeight.Width = comboW;
        _imageContentWidth.Width = comboW;
        _imageJpegQuality.Width = this.ScaleForDpi(90);
        _imageJpegQuality.Height = this.ScaleForDpi(28);
        _imageJpegQualityValue.Width = this.ScaleForDpi(36);
        _imageJpegQualityValue.Height = this.ScaleForDpi(28);
        _pdfHeaderPreset.Width = comboW;
        _pdfFooterPreset.Width = comboW;
        _pageSize.Width = comboW;


        var btnW = this.ScaleForDpi(64);
        var btnH = this.ScaleForDpi(26);
        _exportButton.Width = btnW;
        _exportButton.Height = btnH;
        _cancelButton.Width = btnW;
        _cancelButton.Height = btnH;
        _lastSettingsButton.MinimumSize = new Size(this.ScaleForDpi(108), btnH);
    }

    private void ApplyMargins(int presetIndex)
    {
        var p = MarginPresets[presetIndex];
        _marginTop = p.Top;
        _marginBottom = p.Bottom;
        _marginLeft = p.Left;
        _marginRight = p.Right;
        UpdateMarginLabel();
    }

    private void UpdateMarginLabel()
    {
        _marginLabel.Text = Loc.Format(
            "export.marginSummary",
            FormatMillimeters(_marginTop),
            FormatMillimeters(_marginBottom),
            FormatMillimeters(_marginLeft),
            FormatMillimeters(_marginRight));
    }

    private static string FormatMillimeters(float value)
    {
        return value.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture);
    }

    private void OpenCustomMarginDialog()
    {
        var oldTop = _marginTop;
        var oldBottom = _marginBottom;
        var oldLeft = _marginLeft;
        var oldRight = _marginRight;
        using var dialog = new MarginDialog(_marginTop, _marginBottom, _marginLeft, _marginRight);
        if (dialog.ShowDialog(this) != DialogResult.OK) return;
        _marginTop = dialog.MarginTop;
        _marginBottom = dialog.MarginBottom;
        _marginLeft = dialog.MarginLeft;
        _marginRight = dialog.MarginRight;
        if (!SameMargin(oldTop, _marginTop)
            || !SameMargin(oldBottom, _marginBottom)
            || !SameMargin(oldLeft, _marginLeft)
            || !SameMargin(oldRight, _marginRight))
        {
            _marginPreset.SelectedIndex = 3;
        }
        UpdateMarginLabel();
    }

    private void OpenPdfHeaderFooterDialog()
    {
        using var dialog = new PdfHeaderFooterDialog(_pdfHeaderCustom, _pdfFooterCustom);
        if (dialog.ShowDialog(this) != DialogResult.OK) return;

        _pdfHeaderCustom = dialog.HeaderText;
        _pdfFooterCustom = dialog.FooterText;
        if (!string.IsNullOrWhiteSpace(_pdfHeaderCustom))
            SelectHeaderFooterPresetById(_pdfHeaderPreset, HeaderFooterCustom);
        if (!string.IsNullOrWhiteSpace(_pdfFooterCustom))
            SelectHeaderFooterPresetById(_pdfFooterPreset, HeaderFooterCustom);
    }

    private static void InitHeaderFooterPreset(ComboBox combo)
    {
        combo.Items.Clear();
        combo.Items.AddRange(HeaderFooterPresets.Select(p => Loc.Get(p.LabelKey)).ToArray());
        combo.SelectedIndex = 0;
    }

    private static void SelectHeaderFooterPreset(ComboBox combo, string? preset, string? customText)
    {
        var id = NormalizeHeaderFooterPreset(preset);
        if (!string.IsNullOrWhiteSpace(customText) && id == HeaderFooterNone)
        {
            id = HeaderFooterCustom;
        }
        SelectHeaderFooterPresetById(combo, id);
    }

    private static void SelectHeaderFooterPresetById(ComboBox combo, string preset)
    {
        var id = NormalizeHeaderFooterPreset(preset);
        for (var i = 0; i < HeaderFooterPresets.Length; i++)
        {
            if (HeaderFooterPresets[i].Id == id)
            {
                combo.SelectedIndex = i;
                return;
            }
        }
        combo.SelectedIndex = 0;
    }

    private static string GetSelectedHeaderFooterPreset(ComboBox combo) =>
        combo.SelectedIndex >= 0 && combo.SelectedIndex < HeaderFooterPresets.Length
            ? HeaderFooterPresets[combo.SelectedIndex].Id
            : HeaderFooterNone;

    private static string NormalizeHeaderFooterPreset(string? preset) =>
        HeaderFooterPresets.Any(p => p.Id == preset) ? preset! : HeaderFooterNone;

    private static (string Text, string Alignment) ResolvePdfHeaderFooter(ComboBox combo, string customText)
    {
        return GetSelectedHeaderFooterPreset(combo) switch
        {
            HeaderFooterTitleLeft => ("{document-title}", "left"),
            HeaderFooterPageCenter => ("{page}", "center"),
            HeaderFooterPageRight => ("{page}", "right"),
            HeaderFooterPageTotalCenter => (Loc.Get("export.headerFooterPageTotalTemplate"), "center"),
            HeaderFooterCustom => (customText, "center"),
            _ => ("", ""),
        };
    }

    private static Label NewInlineLabel(string text)
    {
        return new Label
        {
            Text = text,
            AutoSize = true,
            TextAlign = ContentAlignment.MiddleLeft,
            Anchor = AnchorStyles.Left,
            Margin = new Padding(0, 3, 6, 3),
        };
    }
}

internal sealed record ExportOptions(
    string Format,
    string PaperSize,
    bool Landscape,
    float MarginTop,
    float MarginBottom,
    float MarginLeft,
    float MarginRight,
    string HtmlHeader,
    string HtmlFooter,
    string PdfHeaderText,
    string PdfHeaderAlignment,
    string PdfFooterText,
    string PdfFooterAlignment,
    string PdfHeaderPreset,
    string PdfFooterPreset,
    string PdfHeaderCustom,
    string PdfFooterCustom,
    string Style,
    string ColorScheme,
    bool KeepTablesTogether,
    bool KeepHeadingsWithNextBlock,
    int ImageMaxHeight,
    int ImageContentWidth,
    float ImageScale,
    string ImageFormat,
    int ImageJpegQuality,
    string OutputPath,
    string WebTitle = "");
