using System.Diagnostics;
using MarkLeaf.Commands;
using MarkLeaf.Native;
using MarkLeaf.Native.ModernMenus;
using MarkLeaf.Services;
using MarkLeaf.Services.Settings;
using MarkLeaf.Services.Styles;

namespace MarkLeaf.UI;

internal sealed partial class MainForm
{
    private void SetMarkdownStyle(string style)
    {
        _markdownStyle = StyleService.TryGetStyle(style) is not null ? style : StyleService.DefaultStyleId;
        _settings.MarkdownStyle = _markdownStyle;
        var editor = _settings.Editor;
        _editorHost?.ApplyCssVariables(editor.VisualLineHeight, editor.VisualFontSize, editor.VisualMaxContentWidth, editor.SourceFontSize, editor.SourceFontFamily, editor.SourceCjkFontFamily, editor.CjkLanguageTag.ToBcp47(), editor.VisualCjkAutoSpacing, editor.VisualIgnoreMaxContentWidth, editor.VisualAdaptiveJustification, editor.AllowTableColumnResize);
        _editorHost?.ApplySourceSettings(editor.SourceIndentWidth);
        _editorHost?.ApplyAutoConvertUnsafeEmphasis(editor.AutoConvertUnsafeEmphasis);
        _editorHost?.ApplyMarkdownEditingSettings(editor);
        _editorHost?.ExecuteCommand("setStyle", _markdownStyle);
        _menuService.RefreshStates();
    }

    private void ToggleFollowSystemColorMode()
    {
        var follow = !_settings.Appearance.FollowSystemColorMode;
        if (!follow) _settings.ColorTheme = _colorTheme;
        _settings.Appearance.FollowSystemColorMode = follow;
        ApplyEffectiveColorTheme();
        SaveSettings();
    }

    private void SetColorTheme(string themeId)
    {
        ApplyColorTheme(themeId, persistManualChoice: true);
    }

    private void ShowColorThemes()
    {
        ShowThemeSettings();
    }

    private void ShowThemeSettings(int? pageIndex = null)
    {
        using var dialog = new Dialogs.ColorThemeDialog(
            _settings.ColorTheme,
            _settings.Appearance.FollowSystemColorMode,
            _settings.Appearance.DefaultLightThemeId,
            _settings.Appearance.DefaultDarkThemeId,
            (themeId, followSystem, defaultLight, defaultDark) =>
            {
                _settings.ColorTheme = themeId;
                _settings.Appearance.FollowSystemColorMode = followSystem;
                _settings.Appearance.DefaultLightThemeId = defaultLight;
                _settings.Appearance.DefaultDarkThemeId = defaultDark;
                ColorThemeService.DefaultLightThemeId = defaultLight;
                ColorThemeService.DefaultDarkThemeId = defaultDark;
                if (followSystem) ApplyEffectiveColorTheme();
                else ApplyColorTheme(themeId, persistManualChoice: false);
                SaveSettings();
            },
            AddThemeFromFile,
            OpenThemeFolder,
            _markdownStyle,
            styleId =>
            {
                SetMarkdownStyle(styleId);
                SaveSettings();
            });
        dialog.Open(this, pageIndex);
    }

    private void ShowTypographyStyles()
    {
        ShowThemeSettings(1);
    }

    private void ToggleCodeHighlight()
    {
        _settings.Appearance.ShowCodeHighlight = !_settings.Appearance.ShowCodeHighlight;
        ApplyCodeHighlightVisibility();
        _menuService.RefreshStates();
        SaveSettings();
    }

    private void ApplyCodeHighlightVisibility()
    {
        _editorHost?.ExecuteCommand("setCodeHighlightVisible", _settings.Appearance.ShowCodeHighlight ? "1" : "0");
    }

    private void ApplyEffectiveColorTheme()
    {
        var themeId = _settings.Appearance.FollowSystemColorMode
            ? ColorThemeService.GetSystemDefaultThemeId()
            : _settings.ColorTheme;
        ApplyColorTheme(themeId, persistManualChoice: false);
    }

    private void ApplyColorTheme(string themeId, bool persistManualChoice)
    {
        if (ColorThemeService.TryGetTheme(themeId) is null) return;
        _colorTheme = themeId;
        ColorThemeService.SetActiveTheme(themeId);
        if (persistManualChoice)
        {
            _settings.ColorTheme = themeId;
        }
        ApplySidebarColors();
        _editorHost?.ApplyStyles(StyleService.BaseCss, StyleService.Styles, _markdownStyle);
        _menuService.RefreshStates();
        ApplyWindowDarkMode(ColorThemeService.IsActiveThemeDark());
    }

    private void ApplyWindowDarkMode(bool dark)
    {
        DarkModeService.Apply(dark);
        if (!IsHandleCreated) return;
        var value = dark ? 1 : 0;
        NativeMethods.DwmSetWindowAttribute(
            Handle,
            NativeMethods.DwmwaUseImmersiveDarkMode,
            ref value,
            sizeof(int));
        NativeMethods.SetWindowPos(Handle, 0, 0, 0, 0, 0,
            NativeMethods.SwpNoMove | NativeMethods.SwpNoSize
            | NativeMethods.SwpNoZOrder | NativeMethods.SwpFrameChanged);
        NativeMethods.DrawMenuBar(Handle);

        ApplyThemeTitleBarColor();
    }

    private void ApplyThemeTitleBarColor()
    {
        Color? titleBarColor = null;
        if (_settings.Appearance.UseThemeTitleBarColor)
        {
            var colorName = _focusMode ? "bg-primary" : "bg-secondary";
            if (ColorThemeService.GetActiveColors().TryGetValue(colorName, out var themeColor))
                titleBarColor = themeColor;
        }
        DarkModeService.SetWindowTitleBarColor(this, titleBarColor);
    }

    private void OnSystemPreferenceChanged(object sender, Microsoft.Win32.UserPreferenceChangedEventArgs e)
    {
        if (e.Category != Microsoft.Win32.UserPreferenceCategory.General)
            return;
        if (!_settings.Appearance.FollowSystemColorMode)
            return;

        var targetThemeId = ColorThemeService.GetSystemDefaultThemeId();
        if (string.Equals(_colorTheme, targetThemeId, StringComparison.Ordinal))
            return;

        BeginInvoke(ApplyEffectiveColorTheme);
    }

    private void ApplySidebarColors()
    {
        var colors = ColorThemeService.GetActiveColors();
        if (colors.Count == 0) return;

        var primaryBg = colors.TryGetValue("bg-primary", out var primary) ? primary : Color.White;
        var sidebarBg = colors.TryGetValue("bg-secondary", out var secondary) ? secondary : primaryBg;
        var sidebarColors = new Dictionary<string, Color>(colors, StringComparer.Ordinal)
        {
            ["bg-primary"] = sidebarBg,
        };

        _sidebarPanel.BackColor = sidebarBg;
        _sidebarLayout.BackColor = sidebarBg;
        _sidebarContentHost.BackColor = sidebarBg;
        _workspacePanelHost.BackColor = sidebarBg;
        _outlinePanelHost.BackColor = sidebarBg;
        _detachedOutlinePanel.BackColor = sidebarBg;
        _detachedOutlineLayout.BackColor = sidebarBg;
        _detachedOutlineContentHost.BackColor = sidebarBg;
        _sidebarSplit.Panel1.BackColor = sidebarBg;
        _workspaceContentPanel.BackColor = sidebarBg;
        _sidebarSearchBar.BackColor = sidebarBg;
        if (_searchResultsHost is not null)
        {
            _searchResultsHost.BackColor = sidebarBg;
        }

        _sidebarSplit.Panel2.BackColor = primaryBg;
        _outlineSplit.Panel1.BackColor = primaryBg;
        _outlineSplit.Panel2.BackColor = sidebarBg;
        _editorPanel.BackColor = primaryBg;
        UpdateEditorAreaBackground(colors);
        _documentTabBar.ApplyThemeColors(colors);
        if (_editorLoadingView is not null)
        {
            _editorLoadingView.BackColor = primaryBg;
        }
        if (colors.TryGetValue("bg-selected", out var splitter))
        {
            _sidebarSplit.BackColor = splitter;
            _outlineSplit.BackColor = splitter;
        }

        if (_statusStrip is not null)
        {
            if (_statusStrip.Renderer is SolidStatusBarRenderer statusRenderer
                && colors.TryGetValue("bg-selected", out var statusBorder))
            {
                statusRenderer.BorderColor = statusBorder;
            }
            if (colors.TryGetValue("bg-hover", out var statusBg))
                _statusStrip.BackColor = statusBg;
            if (colors.TryGetValue("text-secondary", out var statusText))
            {
                _statusStrip.ForeColor = statusText;
                foreach (ToolStripItem item in _statusStrip.Items)
                {
                    if (item == _viewToggleButton) continue;
                    item.ForeColor = statusText;
                }
            }
        }

        _sidebarTabBar.ApplyThemeColors(sidebarColors);
        _sidebarSearchBar.ApplyThemeColors(sidebarColors);
        _detachedOutlineTabBar.ApplyThemeColors(sidebarColors);
        _detachedOutlineSearchBar.ApplyThemeColors(sidebarColors);
        _openFolderPrompt.ApplyThemeColors(sidebarColors);
        _workspaceTree.ApplyThemeColors(sidebarColors);
        _workspaceDocumentList.ApplyThemeColors(sidebarColors);
        _outlineTree.ApplyThemeColors(sidebarColors);
        if (_searchResultsView is not null)
        {
            _searchResultsView.ApplyThemeColors(sidebarColors);
        }

        if (colors.TryGetValue("bg-secondary", out var menuBg)
            || colors.TryGetValue("bg-primary", out menuBg))
        {
            _menuBgBrush.Dispose();
            _menuBgBrush = new SolidBrush(menuBg);
        }
        if (colors.TryGetValue("bg-hover", out var menuHl))
        {
            _menuHighlightBrush.Dispose();
            _menuHighlightBrush = new SolidBrush(menuHl);
        }
        if (colors.TryGetValue("bg-selected", out var menuSeparator))
        {
            _menuSeparatorBrush.Dispose();
            _menuSeparatorBrush = new SolidBrush(menuSeparator);
        }
        if (colors.TryGetValue("text-primary", out var menuText))
        {
            _menuTextBrush.Dispose();
            _menuTextBrush = new SolidBrush(menuText);
        }
        if (colors.TryGetValue("text-tertiary", out var menuDisabled))
        {
            _menuDisabledBrush.Dispose();
            _menuDisabledBrush = new SolidBrush(menuDisabled);
        }
        // 「在标签页栏显示菜单」没有原生菜单栏，这里的结果只用于弹出菜单的深浅配色，跟随当前主题。
        _menuDarkMode = _settings.Appearance.MenuBarStyle switch
        {
            Services.Settings.MenuBarStyle.Always => true,
            Services.Settings.MenuBarStyle.System => false,
            _ => ColorThemeService.IsActiveThemeDark(),
        };
        ConfigureMenuBarTypography(_effectiveDpi);
    }

    private void UpdateEditorAreaBackground(IReadOnlyDictionary<string, Color>? colors = null)
    {
        colors ??= ColorThemeService.GetActiveColors();
        var primaryBg = colors.TryGetValue("bg-primary", out var primary)
            ? primary
            : SystemColors.Window;
        var emptyBg = colors.TryGetValue("bg-secondary", out var secondary)
            ? secondary
            : primaryBg;
        _editorAreaPanel.BackColor = _openDocuments.Count == 0 ? emptyBg : primaryBg;
    }

    private void AddThemeFromFile()
    {
        var directory = StyleService.StylesDirectory;
        if (string.IsNullOrWhiteSpace(directory) || !Directory.Exists(directory))
        {
            ShowMessage(this, Loc.Get("error.themeFolderNotFound"), "MarkLeaf",
                MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        using var dialog = new OpenFileDialog
        {
            Title = Loc.Get("dialog.selectThemeCss"),
            Filter = Loc.Get("fileFilter.css"),
            DefaultExt = "css",
            Multiselect = false,
        };
        if (dialog.ShowDialog(this) != DialogResult.OK)
            return;

        var sourceFile = dialog.FileName;
        if (!File.Exists(sourceFile))
            return;

        if (!ColorThemeService.CanImport(sourceFile))
        {
            ShowMessage(this, Loc.Get("error.invalidThemeFile"), "MarkLeaf",
                MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        var destFile = Path.Combine(directory, Path.GetFileName(sourceFile));
        if (File.Exists(destFile))
        {
            var choice = MessageBox.Show(
                this,
                Loc.Format("dialog.themeFileExists", Path.GetFileName(destFile)),
                Loc.Get("dialog.fileExistsTitle"),
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Warning,
                MessageBoxDefaultButton.Button2);
            if (choice != DialogResult.Yes)
                return;
        }

        try
        {
            File.Copy(sourceFile, destFile, overwrite: true);
            RefreshColorThemes();
            _logger.Info($"Theme file added: {Path.GetFileName(destFile)}");
        }
        catch (Exception exception)
        {
            ShowMessage(this, Loc.Format("error.copyThemeFailed", exception.Message),
                "MarkLeaf", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private void RefreshColorThemes()
    {
        var directory = StyleService.StylesDirectory;
        if (string.IsNullOrWhiteSpace(directory) || !Directory.Exists(directory)) return;
        ColorThemeService.Initialize(directory);
        _colorTheme = _settings.Appearance.FollowSystemColorMode
            ? ColorThemeService.GetSystemDefaultThemeId()
            : ColorThemeService.TryGetTheme(_colorTheme) is not null
                ? _colorTheme
                : ColorThemeService.All.Count > 0 ? ColorThemeService.All[0].Id : "white";
        ColorThemeService.SetActiveTheme(_colorTheme);
        _editorHost?.ApplyStyles(StyleService.BaseCss, StyleService.Styles, _markdownStyle);
        ApplySidebarColors();
        _menuService.RefreshStates();
    }

    private void OpenThemeFolder()
    {
        var directory = StyleService.StylesDirectory;
        if (string.IsNullOrWhiteSpace(directory) || !Directory.Exists(directory))
        {
            ShowMessage(this, Loc.Get("error.themeFolderNotFound"), "MarkLeaf",
                MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        try
        {
            Process.Start(
                new ProcessStartInfo("explorer.exe", $"\"{directory}\"")
                { UseShellExecute = false });
        }
        catch (Exception exception)
        {
            ShowMessage(this, Loc.Format("error.openThemeFolderFailed", exception.Message),
                "MarkLeaf", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private void SetZoomPercent(int percent)
    {
        var target = NearestZoom(percent);
        _zoomPercent = target;
        _settings.Appearance.ZoomPercent = target;
        _zoomLabel.Text = $"{target}%";
        _editorHost?.SetZoomPercent(target);
        _menuService.RefreshStates();
    }

    private async void ShowZoomMenu()
    {
        var options = AppearanceSettings.ZoomPercentOptions;
        var model = StatusBarMenuModel.Zoom(_zoomPercent, options);
        var command = await _menuService.ShowHostPopupMenuAsync(
            this, StatusBarPopupPoint(_zoomLabel), DeviceDpi, _menuDarkMode, model);
        var index = (int?)command - (int)AppCommand.StatusZoom50;
        if (index >= 0 && index < options.Length)
        {
            SetZoomPercent(options[index.Value]);
        }
    }

    private static int NextZoom(int current, int delta)
    {
        var options = AppearanceSettings.ZoomPercentOptions;
        if (options.Length == 0)
        {
            return 100;
        }

        var index = Array.IndexOf(options, current);
        if (index < 0)
        {
            index = 0;
        }

        return options[Math.Clamp(index + delta, 0, options.Length - 1)];
    }

    private static int NearestZoom(int percent)
    {
        var options = AppearanceSettings.ZoomPercentOptions;
        if (options.Length == 0)
        {
            return 100;
        }

        var closest = options[0];
        foreach (var option in options)
        {
            if (Math.Abs(option - percent) < Math.Abs(closest - percent))
            {
                closest = option;
            }
        }

        return closest;
    }

    private void ApplyBlockHandleVisibility()
    {
        var visible = _settings.Editor.ShowParagraphBlockHandle
            && _document is { } blockHandleDocument
            && !blockHandleDocument.IsReadOnly
            && !blockHandleDocument.IsUserReadOnly
            && !_focusMode;
        _editorHost?.ApplyBlockHandleVisibility(visible);
    }

    private void ToggleEditorFocusMode()
    {
        _editorFocusMode = !_editorFocusMode;
        _editorHost?.SetEditorFocusMode(_editorFocusMode);
        _menuService.RefreshStates();
    }

    private void ToggleEditorTypewriterMode()
    {
        _editorTypewriterMode = !_editorTypewriterMode;
        _editorHost?.SetEditorTypewriterMode(_editorTypewriterMode);
        _menuService.RefreshStates();
    }

    private void ToggleReadOnlyMode()
    {
        if (_document is null)
        {
            return;
        }

        // 文件级只读（权限不足或"以只读方式打开"）不能经菜单切回可写；
        // 该状态下菜单项已被禁用，这里只兜底。
        if (_document.IsReadOnly)
        {
            SetStatus(Loc.Get("status.readOnlyFileLocked"));
            return;
        }

        _document.IsUserReadOnly = !_document.IsUserReadOnly;
        ApplyReadOnlyMode();
    }

    private void ApplyReadOnlyMode()
    {
        if (_document is null)
        {
            return;
        }

        var readOnly = _document.IsReadOnly || _document.IsUserReadOnly;
        _editorHost?.SetReadOnly(readOnly);
        SetStatus(Loc.Get(readOnly ? "status.readOnlyEnabled" : "status.readOnlyDisabled"));
        ApplyBlockHandleVisibility();
        UpdateDocumentChrome();
        _menuService.RefreshStates();
    }

    private bool UseTabBarMenu => _editorFullScreen
        || _settings.Appearance.MenuBarStyle == Services.Settings.MenuBarStyle.TabBar;

    private void ApplyMenuPresentation()
    {
        var showTabBarMenu = !_focusMode && UseTabBarMenu;
        _documentTabBar.SetMenuTextOptions(
            _settings.Appearance.ShowMenuKeyboardShortcuts,
            _settings.Appearance.ShowMenuMnemonics,
            _settings.General.UiLanguage);
        _documentTabBar.SetFullScreenMenuVisible(showTabBarMenu);
        if (!IsHandleCreated || IsDisposed)
        {
            return;
        }

        if (_focusMode || UseTabBarMenu)
        {
            _menuService.Detach();
            MainMenuStrip = null;
        }
        else
        {
            _menuService.Attach(Handle);
        }
    }

    private void ToggleEditorFullScreen()
    {
        if (!_editorFullScreen)
        {
            _boundsBeforeEditorFullScreen = WindowState == FormWindowState.Normal ? Bounds : RestoreBounds;
            _windowStateBeforeEditorFullScreen = WindowState;
            _borderStyleBeforeEditorFullScreen = FormBorderStyle;

            _editorFullScreen = true;
            ApplyMenuPresentation();
            WindowState = FormWindowState.Normal;
            FormBorderStyle = FormBorderStyle.None;
            Bounds = Screen.FromControl(this).Bounds;
            FocusEditorAfterWindowModeChange();
            return;
        }

        _editorFullScreen = false;
        WindowState = FormWindowState.Normal;
        FormBorderStyle = _borderStyleBeforeEditorFullScreen;
        Bounds = _boundsBeforeEditorFullScreen;
        ApplyMenuPresentation();
        if (_windowStateBeforeEditorFullScreen == FormWindowState.Maximized)
        {
            WindowState = FormWindowState.Maximized;
        }
        FocusEditorAfterWindowModeChange();
        _menuService.RefreshStates();
    }

    private void FocusEditorAfterWindowModeChange()
    {
        if (_webView is null || _webView.IsDisposed) return;
        _webView.Focus();
        if (IsHandleCreated)
            BeginInvoke(() => { if (!_webView.IsDisposed) _webView.Focus(); });
    }

    private void ToggleFocusMode()
    {
        if (!_focusMode)
        {
            _sidebarVisibleBeforeFocus = !_sidebarSplit.Panel1Collapsed;
            _outlineDetachedBeforeFocus = _outlineDetached;
            _statusBarVisibleBeforeFocus = _statusStrip?.Visible != false;
            if (_outlineDetachedBeforeFocus)
                MergeOutlineSidebarImmediately();
            if (_sidebarVisibleBeforeFocus)
                CollapseSidebar();
            _documentTabBar.SetDisplaySuppressed(true);
            if (_statusStrip is not null) _statusStrip.Visible = false;
            _focusMode = true;
            ApplyThemeTitleBarColor();
            ApplyMenuPresentation();
            ApplyBlockHandleVisibility();
            SetStatus(Loc.Get("status.focusModeOn"));
            return;
        }

        _focusMode = false;
        ApplyThemeTitleBarColor();
        ApplyBlockHandleVisibility();
        ApplyMenuPresentation();
        if (!IsDisposed)
        {
            if (_statusStrip is not null)
                _statusStrip.Visible = ViewNavigationPolicy.RestoreStatusBarVisible(new(
                    _sidebarVisibleBeforeFocus,
                    _outlineDetachedBeforeFocus,
                    _statusBarVisibleBeforeFocus));
        }
        _documentTabBar.SetDisplaySuppressed(false);
        // With the tab-bar menu style, the tab bar also hosts the menu when
        // there are no documents. A separate top menu must remain visible in
        // that state, so do not restore the stale pre-focus Visible value.
        _documentTabBar.Visible = _openDocuments.Count > 0 || UseTabBarMenu;

        if (_sidebarVisibleBeforeFocus)
        {
            _restoreDetachedOutlineAfterSidebarExpand = _outlineDetachedBeforeFocus;
            ExpandSidebar();
        }
        else if (_outlineDetachedBeforeFocus)
        {
            DetachOutlineSidebar();
        }
        _outlineDetachedBeforeFocus = false;
        SetStatus(Loc.Get("status.focusModeOff"));
    }
}
