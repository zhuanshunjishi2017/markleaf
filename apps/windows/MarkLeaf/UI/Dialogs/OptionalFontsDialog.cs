using MarkLeaf.Services;
using MarkLeaf.Services.ExternalLinks;
using MarkLeaf.Services.OptionalFonts;
using MarkLeaf.Native;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Controls;

namespace MarkLeaf.UI.Dialogs;

/// <summary>
/// 可选字体管理器：每个字体包一行，只安装清单里经过许可、摘要和字体内部名称校验的字体包。
/// 列表、按钮和确认流程与 macOS、安卓的同一窗口一致；某个状态下能做什么由
/// OptionalFontActionState 决定，窗口只负责把它画出来。
/// </summary>
internal sealed class OptionalFontsDialog : Form
{
    private readonly OptionalFontInstaller _installer;
    private readonly string? _currentStyleId;
    private readonly DataGridView _grid = new();
    private readonly Label _intro = new();
    private readonly Label _notice = new();
    private readonly ProgressBar _progress = new();
    private readonly Label _status = new();
    private readonly Button _installSelectedButton;
    private readonly Button _installAllButton;
    private readonly Button _uninstallButton;
    private readonly Button _licenseButton;
    private readonly CancellationTokenSource _lifetime = new();
    private Dictionary<string, OptionalFontPackStatus> _statuses = new(StringComparer.Ordinal);
    private bool _busy;
    private bool _selectionClearedOnFirstShow;
    private bool _lifetimeDisposed;

    public OptionalFontsDialog(string? currentStyleId = null)
        : this(new OptionalFontInstaller(), currentStyleId)
    {
    }

    internal OptionalFontsDialog(OptionalFontInstaller installer, string? currentStyleId)
    {
        _installer = installer;
        _currentStyleId = currentStyleId;
        Text = Loc.Get("dialog.optionalFontsTitle");
        FormBorderStyle = FormBorderStyle.FixedDialog;
        StartPosition = FormStartPosition.CenterParent;
        MaximizeBox = MinimizeBox = false;
        ShowInTaskbar = false;
        AutoScaleMode = AutoScaleMode.Dpi;
        Size = new Size(this.ScaleForDpi(740), this.ScaleForDpi(440));

        _intro.Text = Loc.Get("dialog.optionalFontsIntro");
        _intro.AutoSize = true;
        _intro.MaximumSize = new Size(this.ScaleForDpi(700), 0);
        _intro.Margin = new Padding(this.ScaleForDpi(3), 0, this.ScaleForDpi(3), this.ScaleForDpi(8));
        // 当前排版样式缺字体包时提示在这里；不缺就不占位置
        _notice.AutoSize = true;
        _notice.MaximumSize = new Size(this.ScaleForDpi(700), 0);
        _notice.Margin = new Padding(this.ScaleForDpi(3), 0, this.ScaleForDpi(3), this.ScaleForDpi(8));
        _notice.Visible = false;

        _grid.Dock = DockStyle.Fill;
        _grid.ReadOnly = true;
        _grid.AllowUserToAddRows = false;
        _grid.AllowUserToResizeColumns = true;
        _grid.AllowUserToResizeRows = false;
        _grid.RowHeadersVisible = false;
        _grid.SelectionMode = DataGridViewSelectionMode.FullRowSelect;
        _grid.MultiSelect = false;
        _grid.AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill;
        _grid.Columns.Add("theme", Loc.Get("dialog.optionalFontsTheme"));
        _grid.Columns.Add("font", Loc.Get("dialog.optionalFontsName"));
        _grid.Columns.Add("installed", Loc.Get("dialog.optionalFontsStatusColumn"));
        _grid.Columns["theme"]!.FillWeight = 26F;
        _grid.Columns["font"]!.FillWeight = 36F;
        _grid.Columns["installed"]!.FillWeight = 38F;
        _grid.Columns["theme"]!.MinimumWidth = this.ScaleForDpi(110);
        _grid.Columns["font"]!.MinimumWidth = this.ScaleForDpi(190);
        _grid.Columns["installed"]!.MinimumWidth = this.ScaleForDpi(230);
        _grid.ColumnHeadersHeightSizeMode = DataGridViewColumnHeadersHeightSizeMode.AutoSize;
        _grid.EnableDoubleBuffering();
        _grid.SelectionChanged += OnSelectionChanged;

        _progress.Style = ProgressBarStyle.Marquee;
        _progress.MarqueeAnimationSpeed = 30;
        _progress.Size = new Size(this.ScaleForDpi(110), this.ScaleForDpi(16));
        _progress.Anchor = AnchorStyles.Left;
        _progress.Visible = false;
        _status.Dock = DockStyle.Fill;
        _status.AutoEllipsis = true;
        _status.TextAlign = ContentAlignment.MiddleLeft;
        var progressRow = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            AutoSize = true,
            ColumnCount = 2,
            Margin = new Padding(this.ScaleForDpi(3), this.ScaleForDpi(6), this.ScaleForDpi(3), this.ScaleForDpi(2)),
        };
        progressRow.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        progressRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        progressRow.Controls.Add(_progress, 0, 0);
        progressRow.Controls.Add(_status, 1, 0);

        _installSelectedButton = NewButton("dialog.optionalFontsInstallSelected", async (_, _) => await InstallAsync(false));
        _installAllButton = NewButton("dialog.optionalFontsInstallAll", async (_, _) => await InstallAsync(true));
        _uninstallButton = NewButton("dialog.optionalFontsUninstallSelected", async (_, _) => await UninstallAsync());
        _licenseButton = NewButton("dialog.optionalFontsViewLicense", (_, _) => OpenLicense());
        var close = new Button { Text = Loc.Get("common.close"), AutoSize = true, Anchor = AnchorStyles.Right | AnchorStyles.Bottom };
        close.Click += (_, _) => Close();
        var actions = new FlowLayoutPanel
        {
            Dock = DockStyle.Fill,
            AutoSize = true,
            WrapContents = false,
            Margin = new Padding(this.ScaleForDpi(3), this.ScaleForDpi(6), this.ScaleForDpi(3), 0),
        };
        actions.Controls.AddRange([_installSelectedButton, _installAllButton, _uninstallButton, _licenseButton]);
        var buttonRow = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, ColumnCount = 2, Margin = Padding.Empty };
        buttonRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        buttonRow.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        buttonRow.Controls.Add(actions, 0, 0);
        buttonRow.Controls.Add(close, 1, 0);

        var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 5, Padding = new Padding(this.ScaleForDpi(9)) };
        layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        layout.Controls.Add(_intro, 0, 0);
        layout.Controls.Add(_notice, 0, 1);
        layout.Controls.Add(_grid, 0, 2);
        layout.Controls.Add(progressRow, 0, 3);
        layout.Controls.Add(buttonRow, 0, 4);
        Controls.Add(layout);

        ApplyTheme();
        ReloadRows();
    }

    private static Button NewButton(string key, EventHandler handler)
    {
        var button = new Button { Text = Loc.Get(key), AutoSize = true, Enabled = false };
        button.Click += handler;
        return button;
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        DarkModeService.SetWindowDarkTitleBar(this);
    }

    protected override void OnShown(EventArgs e)
    {
        base.OnShown(e);
        // Creating the grid's handle makes it select its first row by itself, before Load, and that
        // would raise a selection change: the window would open with the first pack highlighted and
        // its buttons enabled although nobody chose anything. Nothing can have been picked before the
        // window was first shown, so that selection is cleared here once.
        if (_selectionClearedOnFirstShow)
        {
            return;
        }

        _selectionClearedOnFirstShow = true;
        _grid.ClearSelection();
        _grid.CurrentCell = null;
        ReloadRows();
    }

    /// <summary>
    /// 表格配色跟随当前主题，与「快捷键」「代码格式化器」窗口的表格共用 <see cref="DialogTableStyle"/>：
    /// 粗体表头、每一格完整框线、选中行取主题的选中色。
    /// </summary>
    private void ApplyTheme()
    {
        var colors = ColorThemeService.GetActiveColors();
        var foreground = colors.GetValueOrDefault("text-primary", SystemColors.ControlText);
        DarkModeService.ApplyDialogDarkMode(this, DialogColors.Secondary, foreground);
        var secondary = colors.GetValueOrDefault("text-secondary", foreground);
        _intro.ForeColor = secondary;
        _status.ForeColor = secondary;
        _notice.ForeColor = foreground;
        DialogTableStyle.Apply(_grid, colors);
    }

    // ---- 列表 ----

    /// <summary>重新读一遍每个字体包的状态并刷新列表，选中的那一行保持选中。</summary>
    private void ReloadRows()
    {
        _statuses = OptionalFontCatalog.Packs.ToDictionary(pack => pack.Id, _installer.Status, StringComparer.Ordinal);
        var selectedId = SelectedPack()?.Id;
        _grid.SelectionChanged -= OnSelectionChanged;
        _grid.SuspendLayout();
        _grid.Rows.Clear();
        foreach (var pack in OptionalFontCatalog.Packs)
        {
            var styleName = StyleService.TryGetStyle(pack.StyleId)?.DisplayName ?? pack.StyleId;
            var index = _grid.Rows.Add(styleName, pack.DisplayName, StatusText(StatusOf(pack)));
            var row = _grid.Rows[index];
            row.Tag = pack;
            foreach (DataGridViewCell cell in row.Cells)
            {
                cell.ToolTipText = cell.Value?.ToString() ?? "";
            }
        }
        // No remembered selection means none: clear the row the grid made current by itself.
        _grid.ClearSelection();
        _grid.CurrentCell = null;
        foreach (DataGridViewRow row in _grid.Rows)
        {
            if (selectedId is not null && row.Tag is OptionalFontPack { Id: var id } && id == selectedId)
            {
                row.Selected = true;
                _grid.CurrentCell = row.Cells[0];
            }
        }
        _grid.SelectionChanged += OnSelectionChanged;
        _grid.ResumeLayout();
        UpdateButtons();
        UpdateNotice();
    }

    private void OnSelectionChanged(object? sender, EventArgs e) => UpdateButtons();

    private OptionalFontPack? SelectedPack() =>
        _grid.SelectedRows.Count == 0 ? null : _grid.SelectedRows[0].Tag as OptionalFontPack;

    private OptionalFontPackStatus StatusOf(OptionalFontPack pack) =>
        _statuses.TryGetValue(pack.Id, out var status) ? status : new OptionalFontPackStatus(OptionalFontPackStatusKind.Missing);

    private OptionalFontActionState ActionsOf(OptionalFontPack pack) => OptionalFontActionState.For(pack, StatusOf(pack));

    private void UpdateButtons()
    {
        var selected = SelectedPack();
        var actions = selected is null ? default(OptionalFontActionState?) : ActionsOf(selected);
        _installSelectedButton.Enabled = !_busy && actions is { CanInstall: true };
        _uninstallButton.Enabled = !_busy && actions is { CanUninstall: true };
        _licenseButton.Enabled = !_busy && actions is { CanOpenLicense: true };
        _installAllButton.Enabled = !_busy && OptionalFontCatalog.Packs.Any(pack => ActionsOf(pack).CanInstall);
    }

    /// <summary>当前排版样式缺字体包时，在列表上方点出缺的是哪几个（与 macOS、安卓同一句）。</summary>
    private void UpdateNotice()
    {
        var missing = new List<string>();
        if (_currentStyleId is { } styleId)
        {
            missing.AddRange(OptionalFontCatalog.Packs
                .Where(pack => pack.StyleId == styleId && pack.IsInstallable
                    && StatusOf(pack).Kind is OptionalFontPackStatusKind.Missing or OptionalFontPackStatusKind.Partial)
                .Select(pack => pack.DisplayName));
            if (missing.Count > 0)
            {
                var styleName = StyleService.TryGetStyle(styleId)?.DisplayName ?? styleId;
                _notice.Text = Loc.Format("dialog.optionalFontsCurrentStyleMissing", styleName, string.Join(", ", missing));
            }
        }
        _notice.Visible = missing.Count > 0;
    }

    private static string StatusText(OptionalFontPackStatus status) => status.Kind switch
    {
        OptionalFontPackStatusKind.Unavailable => LocalizedOrRaw(status.Reason ?? string.Empty),
        OptionalFontPackStatusKind.InstalledByMarkLeaf => Loc.Get("dialog.optionalFontsStatusByMarkLeaf"),
        OptionalFontPackStatusKind.InstalledExternally => Loc.Get("dialog.optionalFontsStatusExternal"),
        OptionalFontPackStatusKind.Partial => Loc.Get("dialog.optionalFontsStatusPartial"),
        _ => Loc.Get("dialog.optionalFontsStatusMissing"),
    };

    // ---- 安装 ----

    private async Task InstallAsync(bool all)
    {
        if (_busy)
        {
            return;
        }
        var targets = CollectInstallTargets(all);
        if (targets.Length == 0)
        {
            return;
        }
        // 许可证名跟着清单走，不在代码里写死；「活字库免费商用授权」有译文，OFL 本身各语言相同
        var names = string.Join("\n", targets.Select(pack => $"• {pack.DisplayName} — {LocalizedOrRaw(pack.License?.Name ?? string.Empty)}"));
        if (MessageBox.Show(
                this,
                Loc.Get("dialog.optionalFontsConfirm") + "\n\n" + names,
                Loc.Get("dialog.optionalFontsInstallTitle"),
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Information,
                MessageBoxDefaultButton.Button2) != DialogResult.Yes)
        {
            return;
        }

        SetBusy(true);
        try
        {
            await _installer.InstallAsync(targets, new Progress<OptionalFontInstallProgress>(ShowProgress), _lifetime.Token);
        }
        catch (OptionalFontInstallException exception)
        {
            // 关窗口取消了下载的，不再弹结果
            if (IsDisposed || exception.Kind == OptionalFontErrorKind.Cancelled)
            {
                return;
            }
            ReloadRows();
            _status.Text = Loc.Get("dialog.optionalFontsInstallFailed");
            MessageBox.Show(this, ErrorMessage(exception), Loc.Get("dialog.optionalFontsInstallFailed"), MessageBoxButtons.OK, MessageBoxIcon.Hand);
            return;
        }
        catch (Exception)
        {
            if (IsDisposed)
            {
                return;
            }
            ReloadRows();
            _status.Text = Loc.Get("dialog.optionalFontsInstallFailed");
            MessageBox.Show(this, Loc.Get("dialog.optionalFontsGenericError"), Loc.Get("dialog.optionalFontsInstallFailed"), MessageBoxButtons.OK, MessageBoxIcon.Hand);
            return;
        }
        finally
        {
            if (!IsDisposed)
            {
                SetBusy(false);
            }
        }
        if (IsDisposed)
        {
            return;
        }
        ReloadRows();
        _status.Text = Loc.Get("dialog.optionalFontsInstallComplete");
        MessageBox.Show(
            this,
            Loc.Get("dialog.optionalFontsRestartHint"),
            Loc.Get("dialog.optionalFontsInstallComplete"),
            MessageBoxButtons.OK,
            MessageBoxIcon.Information);
    }

    private OptionalFontPack[] CollectInstallTargets(bool all)
    {
        if (all)
        {
            return OptionalFontCatalog.Packs.Where(pack => ActionsOf(pack).CanInstall).ToArray();
        }
        return SelectedPack() is { } selected && ActionsOf(selected).CanInstall ? [selected] : [];
    }

    private static string ErrorMessage(OptionalFontInstallException exception) => exception.Kind switch
    {
        OptionalFontErrorKind.DigestMismatch => Loc.Get("dialog.optionalFontsDigestMismatch"),
        OptionalFontErrorKind.UnexpectedPostScriptNames => Loc.Get("dialog.optionalFontsNamesMismatch"),
        OptionalFontErrorKind.CorruptArchive => Loc.Get("dialog.optionalFontsCorruptArchive"),
        OptionalFontErrorKind.HttpStatus => Loc.Format("dialog.optionalFontsHttpError", exception.HttpStatusCode ?? 0),
        OptionalFontErrorKind.RegistrationFailed => Loc.Get("dialog.optionalFontsRegistrationFailed"),
        OptionalFontErrorKind.UnavailablePack => Loc.Get("dialog.optionalFontsUnavailable"),
        _ => Loc.Get("dialog.optionalFontsGenericError"),
    };

    private void ShowProgress(OptionalFontInstallProgress progress)
    {
        if (IsDisposed)
        {
            return;
        }
        var name = progress.Pack.DisplayName;
        _status.Text = progress.Stage switch
        {
            OptionalFontInstallStage.Downloading => Loc.Format("dialog.optionalFontsDownloadingProgress", name, progress.Index, progress.Total),
            OptionalFontInstallStage.Verifying => Loc.Format("dialog.optionalFontsVerifyingProgress", name, progress.Index, progress.Total),
            OptionalFontInstallStage.Installed => Loc.Format("dialog.optionalFontsInstalledProgress", name, progress.Index, progress.Total),
            _ => _status.Text,
        };
    }

    // ---- 卸载 ----

    private async Task UninstallAsync()
    {
        if (_busy || SelectedPack() is not { } pack || !ActionsOf(pack).CanUninstall)
        {
            return;
        }
        if (MessageBox.Show(
                this,
                Loc.Format("dialog.optionalFontsUninstallConfirm", pack.DisplayName),
                Loc.Get("dialog.optionalFontsUninstallTitle"),
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Warning,
                MessageBoxDefaultButton.Button2) != DialogResult.Yes)
        {
            return;
        }

        SetBusy(true);
        _status.Text = Loc.Get("dialog.optionalFontsUninstalling");
        var failed = false;
        try
        {
            await Task.Run(() => _installer.Uninstall(pack), _lifetime.Token);
        }
        catch (Exception)
        {
            failed = true;
        }
        finally
        {
            if (!IsDisposed)
            {
                SetBusy(false);
            }
        }
        if (IsDisposed)
        {
            return;
        }
        ReloadRows();
        _status.Text = Loc.Get(failed ? "dialog.optionalFontsUninstallFailed" : "dialog.optionalFontsUninstallComplete");
        if (failed)
        {
            MessageBox.Show(this, Loc.Get("dialog.optionalFontsUninstallError"), Loc.Get("dialog.optionalFontsUninstallFailed"), MessageBoxButtons.OK, MessageBoxIcon.Hand);
        }
    }

    private void OpenLicense()
    {
        if (SelectedPack()?.License is { } license)
        {
            ExternalLinkService.Open(license.Url);
        }
    }

    // ---- 状态 ----

    private void SetBusy(bool busy)
    {
        _busy = busy;
        _progress.Visible = busy;
        UpdateButtons();
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        base.OnFormClosing(e);
        // 关窗口即取消进行中的下载（与 macOS 一致）
        if (_busy)
        {
            _lifetime.Cancel();
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing && !_lifetimeDisposed)
        {
            _lifetimeDisposed = true;
            _lifetime.Cancel();
            _lifetime.Dispose();
        }
        base.Dispose(disposing);
    }

    /// <summary>清单里的许可证名、不可安装的原因在 zh-CN 里是键；没有译文的（比如 OFL 的名字）原样显示。</summary>
    private static string LocalizedOrRaw(string text)
    {
        var translated = Loc.Get(text);
        var missing = translated.Length > 2 && translated[0] == '<' && translated[^1] == '>';
        return missing ? text : translated;
    }
}
