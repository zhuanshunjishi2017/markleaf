using System.ComponentModel;
using System.Drawing.Drawing2D;
using MarkLeaf.Services;
using MarkLeaf.Services.OptionalFonts;
using MarkLeaf.Services.Styles;
using MarkLeaf.UI.Controls;

namespace MarkLeaf.UI.Dialogs;

internal sealed class ColorThemeDialog : Form
{
    private readonly Action<string, bool, string, string> _apply;
    private readonly ThemeStrip _light = new();
    private readonly ThemeStrip _dark = new();
    private readonly ComboBox _defaultLight = new();
    private readonly ComboBox _defaultDark = new();
    private readonly CheckBox _follow = new();
    private readonly Button _addThemeButton = new();
    private readonly Button _openThemeFolderButton = new();
    private readonly Panel _footerSeparator = new() { Dock = DockStyle.Bottom };
    private readonly TableLayoutPanel _footer = new()
    {
        Dock = DockStyle.Bottom, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
        ColumnCount = 4, RowCount = 2,
    };
    private readonly List<ColorThemeButton> _buttons = [];
    private readonly PreferenceSegmentedTab _tabs = new(
        Loc.Get("dialog.themeSettings.colors"), Loc.Get("dialog.themeSettings.typography"));
    private readonly Panel _pageHost = new() { Dock = DockStyle.Fill };
    private readonly Control _colorPage;
    private readonly StyleStrip _typographyPage = new();
    private readonly List<StyleButton> _styleButtons = [];
    private readonly ToolTip _styleToolTip = new();
    private readonly Action<string> _applyTypographyStyle;
    private string _selectedTypographyStyle;
    private readonly ToolTip _themeToolTip = new();
    private string _manualThemeId;
    private static int _lastPageIndex;
    private bool _optionalFontsChecked;

    public string SelectedThemeId { get; private set; }
    public string DefaultLightThemeId { get; private set; }
    public string DefaultDarkThemeId { get; private set; }
    public bool FollowSystem => _follow.Checked;

    public ColorThemeDialog(
        string selectedThemeId,
        bool followSystem,
        string defaultLightThemeId,
        string defaultDarkThemeId,
        Action<string, bool, string, string> apply,
        Action addTheme,
        Action openThemeFolder,
        string selectedTypographyStyle,
        Action<string> applyTypographyStyle)
    {
        _apply = apply;
        _applyTypographyStyle = applyTypographyStyle;
        _selectedTypographyStyle = selectedTypographyStyle;
        SelectedThemeId = selectedThemeId;
        _manualThemeId = selectedThemeId;
        DefaultLightThemeId = ColorThemeService.TryGetTheme(defaultLightThemeId) is { IsDark: false } ? defaultLightThemeId : ColorThemeService.GetDefaultLightThemeId();
        DefaultDarkThemeId = ColorThemeService.TryGetTheme(defaultDarkThemeId) is { IsDark: true } ? defaultDarkThemeId : ColorThemeService.GetDefaultDarkThemeId();
        Text = Loc.Get("dialog.themeSettings.title");
        FormBorderStyle = FormBorderStyle.Sizable;
        StartPosition = FormStartPosition.Manual;
        MaximizeBox = MinimizeBox = false;
        ShowInTaskbar = false;
        KeyPreview = true;
        AutoScaleMode = AutoScaleMode.Dpi;
        Font = SystemFonts.MessageBoxFont;
        MinimumSize = new Size(this.ScaleForDpi(480), this.ScaleForDpi(340));
        Size = new Size(this.ScaleForDpi(640), this.ScaleForDpi(460));

        BuildThemeRow(_light, ColorThemeService.All.Where(theme => !theme.IsDark));
        BuildThemeRow(_dark, ColorThemeService.All.Where(theme => theme.IsDark));
        var body = new Panel { Dock = DockStyle.Fill, AutoScroll = true };
        var groups = new TableLayoutPanel
        {
            Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink,
            ColumnCount = 1, RowCount = 4, Padding = new Padding(this.ScaleForDpi(12)),
        };
        groups.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        void AddGroup(string key, ThemeStrip strip)
        {
            groups.Controls.Add(new Label { Text = Loc.Get(key), AutoSize = true, Margin = new Padding(this.ScaleForDpi(5)) });
            groups.Controls.Add(strip);
        }
        AddGroup("dialog.colorThemesLight", _light);
        AddGroup("dialog.colorThemesDark", _dark);
        body.Controls.Add(groups);
        _colorPage = body;
        Shown += (_, _) => RevealTheme();
        _typographyPage.Padding = new Padding(this.ScaleForDpi(12), this.ScaleForDpi(8), this.ScaleForDpi(12), this.ScaleForDpi(8));
        foreach (var style in StyleService.Styles)
        {
            var button = new StyleButton(style);
            button.Click += (_, _) => SelectTypographyStyle(style.Id);
            button.MissingFontsClick += (_, _) =>
            {
                using var dialog = new OptionalFontsDialog(_selectedTypographyStyle);
                dialog.ShowDialog(this);
                // 安装或卸载之后，各样式缺不缺字体可能变了
                RefreshMissingFontMarks();
            };
            button.MouseMove += (_, e) =>
            {
                var text = button.IsMissingFontsIconAt(e.Location)
                    ? Loc.Get("dialog.themeSettings.missingFonts")
                    : style.DisplayName;
                if (!string.Equals(_styleToolTip.GetToolTip(button), text, StringComparison.Ordinal))
                    _styleToolTip.SetToolTip(button, text);
            };
            button.MouseLeave += (_, _) => _styleToolTip.SetToolTip(button, style.DisplayName);
            _styleToolTip.SetToolTip(button, style.DisplayName);
            _styleButtons.Add(button);
            _typographyPage.Controls.Add(button);
        }
        _tabs.Dock = DockStyle.Top;
        _tabs.Height = this.ScaleForDpi(38);
        _tabs.TabChanged += (_, index) => ShowPage(index);
        _pageHost.Controls.Add(_colorPage);
        _pageHost.Controls.Add(_typographyPage);
        ShowPage(_lastPageIndex);

        _footer.Padding = new Padding(this.ScaleForDpi(12), this.ScaleForDpi(6), this.ScaleForDpi(12), this.ScaleForDpi(9));
        _follow.Text = Loc.Get("prefs.appearance.followSystemColor");
        _follow.AutoSize = true;
        _follow.Anchor = AnchorStyles.Left;
        _follow.Checked = followSystem;
        _follow.CheckedChanged += (_, _) =>
        {
            var wasDark = ColorThemeService.IsActiveThemeDark();
            if (!_follow.Checked)
                _manualThemeId = ColorThemeService.ActiveThemeId;
            SelectedThemeId = _follow.Checked ? ColorThemeService.GetSystemDefaultThemeId() : _manualThemeId;
            ApplyImmediately();
            UpdateSelection();
            ApplyDialogColors(recreateSystemControls: wasDark != ColorThemeService.IsActiveThemeDark());
            RestoreFocusWhenReady(_follow);
        };
        _addThemeButton.Text = Loc.Get("prefs.appearance.addTheme");
        _addThemeButton.AutoSize = true;
        _addThemeButton.FlatStyle = FlatStyle.System;
        _openThemeFolderButton.Text = Loc.Get("prefs.appearance.openThemeFolder");
        _openThemeFolderButton.AutoSize = true;
        _openThemeFolderButton.FlatStyle = FlatStyle.System;
        _addThemeButton.Click += (_, _) =>
        {
            var previous = ColorThemeService.All.ToArray();
            addTheme();
            if (previous.SequenceEqual(ColorThemeService.All)) return;
            foreach (var button in _buttons)
            {
                _themeToolTip.SetToolTip(button, null);
                button.Dispose();
            }
            _buttons.Clear();
            BuildThemeRow(_light, ColorThemeService.All.Where(theme => !theme.IsDark));
            BuildThemeRow(_dark, ColorThemeService.All.Where(theme => theme.IsDark));
            ApplyThemeGroupDpiMetrics();
            UpdateSelection();
            RevealTheme();
            ApplyDialogColors();
        };
        _openThemeFolderButton.Click += (_, _) => openThemeFolder();
        var buttons = new FlowLayoutPanel { AutoSize = true, Anchor = AnchorStyles.Right, Margin = Padding.Empty, FlowDirection = FlowDirection.RightToLeft, WrapContents = false };
        buttons.Controls.Add(_openThemeFolderButton); buttons.Controls.Add(_addThemeButton);
        _footerSeparator.Height = this.ScaleForDpi(1);
        var actions = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, ColumnCount = 2, Margin = Padding.Empty };
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        actions.Controls.Add(_follow, 0, 0);
        actions.Controls.Add(buttons, 1, 0);
        _footer.Controls.Add(actions, 0, 0);
        _footer.SetColumnSpan(actions, 4);
        AddDefaultSelector(0, "prefs.appearance.defaultLightTheme", _defaultLight);
        AddDefaultSelector(2, "prefs.appearance.defaultDarkTheme", _defaultDark);
        Controls.Add(_pageHost); Controls.Add(_tabs); Controls.Add(_footerSeparator); Controls.Add(_footer);
        UpdateSelection();
        ApplyDialogColors();
        ColorThemeService.ThemeChanged += ActiveThemeChanged;
        Disposed += (_, _) => ColorThemeService.ThemeChanged -= ActiveThemeChanged;
    }

    private void AddDefaultSelector(int column, string key, ComboBox selector)
    {
        _footer.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        _footer.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
        var label = new Label { Text = Loc.Get(key), AutoSize = true, Anchor = AnchorStyles.Left };
        if (column > 0) label.Margin = new Padding(this.ScaleForDpi(16), 0, 0, 0);
        selector.AccessibleName = label.Text;
        selector.DropDownStyle = ComboBoxStyle.DropDownList;
        selector.DisplayMember = nameof(ColorTheme.DisplayName);
        selector.Anchor = AnchorStyles.Left | AnchorStyles.Right;
        selector.DropDownWidth = this.ScaleForDpi(200);
        selector.SelectionChangeCommitted += (_, _) =>
        {
            if (selector.SelectedItem is ColorTheme theme)
                SetDefaultTheme(theme);
        };
        _footer.Controls.Add(label, column, 1);
        _footer.Controls.Add(selector, column + 1, 1);
    }

    private void ActiveThemeChanged()
    {
        if (!_follow.Checked || !IsHandleCreated || IsDisposed) return;
        BeginInvoke(() =>
        {
            if (IsDisposed || !_follow.Checked) return;
            UpdateSelection();
            ApplyDialogColors(false);
        });
    }

    public DialogResult Open(Form owner, int? pageIndex = null)
    {
        var targetPage = pageIndex ?? _lastPageIndex;
        _tabs.SelectedIndex = targetPage;
        ShowPage(targetPage);
        var workingArea = Screen.FromControl(owner).WorkingArea;
        Location = ComputeDialogLocation(owner.Bounds, Size, workingArea);
        return ShowDialog(owner);
    }

    /// <summary>
    /// 与其他设置对话框一致，在所属窗口内水平、垂直居中，并钳制到所在屏幕的工作区，
    /// 避免窗口较高或靠近屏幕边缘时被推出可见区域。
    /// </summary>
    internal static Point ComputeDialogLocation(Rectangle ownerBounds, Size dialogSize, Rectangle workingArea)
    {
        var x = ownerBounds.Left + (ownerBounds.Width - dialogSize.Width) / 2;
        var y = ownerBounds.Top + (ownerBounds.Height - dialogSize.Height) / 2;
        return new Point(
            Math.Clamp(x, workingArea.Left, Math.Max(workingArea.Left, workingArea.Right - dialogSize.Width)),
            Math.Clamp(y, workingArea.Top, Math.Max(workingArea.Top, workingArea.Bottom - dialogSize.Height)));
    }

    private void ShowPage(int index)
    {
        _lastPageIndex = index;
        _colorPage.Visible = index == 0;
        _typographyPage.Visible = index == 1;
        _footer.Visible = index == 0;
        _footerSeparator.Visible = index == 0;
        if (index == 0) { _colorPage.BringToFront(); RevealTheme(); } else _typographyPage.BringToFront();
        if (index == 1 && !_optionalFontsChecked)
        {
            _optionalFontsChecked = true;
            RefreshMissingFontMarks();
        }
    }

    /// <summary>给缺字体的排版样式打上标记。</summary>
    private void RefreshMissingFontMarks()
    {
        var missingStyles = new OptionalFontInstaller().StylesWithMissingFonts();
        foreach (var button in _styleButtons)
        {
            button.HasMissingFonts = missingStyles.Contains(button.Style.Id);
            button.Invalidate();
        }
    }

    private void BuildThemeRow(ThemeStrip panel, IEnumerable<ColorTheme> themes)
    {
        var defaults = panel == _dark ? _defaultDark : _defaultLight;
        defaults.Items.Clear();
        foreach (var theme in themes)
        {
            defaults.Items.Add(theme);
            var button = new ColorThemeButton(theme, GetCurrentThemeColor);
            button.Click += (_, _) => SelectTheme(theme.Id);
            _themeToolTip.SetToolTip(button, theme.DisplayName);
            _buttons.Add(button);
            panel.Controls.Add(button);
        }
    }

    private void SelectTypographyStyle(string id)
    {
        _selectedTypographyStyle = id;
        _applyTypographyStyle(id);
        UpdateTypographySelection();
    }

    private void UpdateTypographySelection()
    {
        foreach (var button in _styleButtons)
        {
            button.Selected = button.Style.Id == _selectedTypographyStyle;
            button.Invalidate();
        }
    }

    private void SelectTheme(string id)
    {
        var focused = ActiveControl;
        var theme = ColorThemeService.TryGetTheme(id);
        if (theme is null) return;
        var wasDark = ColorThemeService.IsActiveThemeDark();
        if (_follow.Checked)
        {
            SetDefaultTheme(theme);
        }
        else
        {
            SelectedThemeId = _manualThemeId = id;
            ApplyImmediately();
            UpdateSelection();
        }
        ApplyDialogColors(recreateSystemControls: wasDark != ColorThemeService.IsActiveThemeDark());
        if (focused is not null)
            RestoreFocusWhenReady(focused);
    }

    private void SetDefaultTheme(ColorTheme theme)
    {
        if (theme.IsDark) DefaultDarkThemeId = theme.Id;
        else DefaultLightThemeId = theme.Id;
        ApplyImmediately();
        UpdateSelection();
    }

    private void UpdateSelection()
    {
        _defaultLight.SelectedItem = ColorThemeService.TryGetTheme(DefaultLightThemeId);
        _defaultDark.SelectedItem = ColorThemeService.TryGetTheme(DefaultDarkThemeId);
        var systemDark = ColorThemeService.IsSystemDarkMode();
        if (_follow.Checked)
            SelectedThemeId = systemDark ? DefaultDarkThemeId : DefaultLightThemeId;
        foreach (var button in _buttons)
        {
            var isModeDefault = button.Theme.Id == (button.Theme.IsDark ? DefaultDarkThemeId : DefaultLightThemeId);
            button.Selected = _follow.Checked ? isModeDefault && button.Theme.IsDark == systemDark : button.Theme.Id == SelectedThemeId;
            button.Emphasized = _follow.Checked && isModeDefault && button.Theme.IsDark != systemDark;
            button.Muted = _follow.Checked && !isModeDefault;
            button.BoldLabel = _follow.Checked ? isModeDefault : button.Theme.Id == SelectedThemeId;
            button.Invalidate();
        }
    }

    private void ApplyDialogColors(bool recreateSystemControls = true)
    {
        var colors = ColorThemeService.GetActiveColors(); Color Get(string name, Color fallback) => colors.TryGetValue(name, out var value) ? value : fallback;
        BackColor = Get("bg-secondary", SystemColors.Control); ForeColor = Get("text-primary", SystemColors.ControlText);
        _tabs.ApplyThemeColors(colors);
        _pageHost.BackColor = BackColor;
        _typographyPage.BackColor = BackColor;
        foreach (var button in _styleButtons) { button.ApplyThemeColors(colors); button.Invalidate(); }
        _light.BackColor = _dark.BackColor = _footer.BackColor = BackColor;
        _footerSeparator.BackColor = Get("bg-selected", SystemColors.ControlDark);
        _follow.BackColor = BackColor;
        _follow.ForeColor = ForeColor;
        foreach (var button in _buttons) button.Invalidate(); UpdateTypographySelection(); Invalidate(true);
        if (recreateSystemControls)
            RecreateSystemControls();
    }

    private void RecreateSystemControls()
    {
        if (!IsHandleCreated) return;
        foreach (var control in new Control[] { _follow, _addThemeButton, _openThemeFolderButton })
        {
            if (!control.IsHandleCreated) continue;
            typeof(Control).GetMethod("RecreateHandle",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)
                ?.Invoke(control, null);
            control.Invalidate(true);
        }
    }

    protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
    {
        var key = keyData & Keys.KeyCode;
        if (_defaultLight.DroppedDown || _defaultDark.DroppedDown ||
            (key != Keys.Escape && (_defaultLight.ContainsFocus || _defaultDark.ContainsFocus)))
            return base.ProcessCmdKey(ref msg, keyData);
        if (key == Keys.Escape)
        {
            Close();
            return true;
        }
        if (key is not (Keys.Left or Keys.Right or Keys.Up or Keys.Down)) return base.ProcessCmdKey(ref msg, keyData);
        if (_tabs.SelectedIndex == 1)
        {
            if (_styleButtons.Count == 0) return true;
            const int columns = 3;
            var styleIndex = Math.Max(0, _styleButtons.FindIndex(button => button.Style.Id == _selectedTypographyStyle));
            styleIndex = key switch
            {
                Keys.Left => Math.Max(0, styleIndex - 1),
                Keys.Right => Math.Min(_styleButtons.Count - 1, styleIndex + 1),
                Keys.Up => Math.Max(0, styleIndex - columns),
                Keys.Down => Math.Min(_styleButtons.Count - 1, styleIndex + columns),
                _ => styleIndex,
            };
            var button = _styleButtons[styleIndex];
            SelectTypographyStyle(button.Style.Id);
            button.Focus();
            _typographyPage.ScrollControlIntoView(button);
            return true;
        }
        if (_buttons.Count == 0) return true;
        var current = ActiveControl as ColorThemeButton ?? _buttons.Find(b => b.Selected) ?? _buttons[0];
        var index = _buttons.IndexOf(current);
        if (key is Keys.Left or Keys.Right)
            index = Math.Clamp(index + (key == Keys.Left ? -1 : 1), 0, _buttons.Count - 1);
        else
        {
            var columns = _light.Columns;
            var lightCount = _light.Controls.Count;
            var inLight = index < lightCount;
            var start = inLight ? 0 : lightCount;
            var count = inLight ? lightCount : _buttons.Count - lightCount;
            var local = index - start;
            var column = local % columns;
            if (key == Keys.Up && local >= columns) index -= columns;
            else if (key == Keys.Down && local - column + columns < count)
                index = start + Math.Min(local + columns, count - 1);
            else if (key == Keys.Down && inLight && lightCount < _buttons.Count)
                index = Math.Min(lightCount + column, _buttons.Count - 1);
            else if (key == Keys.Up && !inLight && lightCount > 0)
                index = Math.Min((lightCount - 1) / columns * columns + column, lightCount - 1);
        }
        var target = _buttons[index];
        SelectTheme(target.Theme.Id);
        target.Focus();
        ((Panel)_colorPage).ScrollControlIntoView(target);
        return true;
    }

    private void RevealTheme()
    {
        if (_colorPage.Visible && _buttons.Find(b => b.Selected) is { } selected)
            ((Panel)_colorPage).ScrollControlIntoView(selected);
    }

    protected override void OnDpiChangedAfterParent(EventArgs e)
    {
        base.OnDpiChangedAfterParent(e);
        ApplyThemeGroupDpiMetrics();
    }

    private void RestoreFocusWhenReady(Control control)
    {
        if (control.IsDisposed) return;
        if (IsHandleCreated) BeginInvoke(() => { if (!control.IsDisposed) control.Focus(); });
        else Shown += RestoreOnShown;

        void RestoreOnShown(object? sender, EventArgs e)
        {
            Shown -= RestoreOnShown;
            if (!control.IsDisposed) control.Focus();
        }
    }
    private void ApplyImmediately() => _apply(_manualThemeId, _follow.Checked, DefaultLightThemeId, DefaultDarkThemeId);
    private Color GetCurrentThemeColor(string name, Color fallback) => ColorThemeService.GetActiveColors().TryGetValue(name, out var value) ? value : fallback;
    private void ApplyThemeGroupDpiMetrics()
    {
        _defaultLight.DropDownWidth = _defaultDark.DropDownWidth = this.ScaleForDpi(200);
        _light.ResizeCards();
        _dark.ResizeCards();
    }

    private sealed class ThemeStrip : FlowLayoutPanel
    {
        public int Columns => Math.Max(1, ClientSize.Width / this.ScaleForDpi(132));

        public ThemeStrip()
        {
            Dock = DockStyle.Fill;
            AutoSize = true;
            AutoSizeMode = AutoSizeMode.GrowAndShrink;
            WrapContents = true;
            Margin = Padding.Empty;
            SizeChanged += (_, _) => ResizeCards();
        }

        public void ResizeCards()
        {
            if (ClientSize.Width < this.ScaleForDpi(100)) return;
            var width = ClientSize.Width / Columns;
            foreach (Control card in Controls)
                card.Width = Math.Max(1, width - card.Margin.Horizontal);
        }
    }

    private sealed class StyleStrip : FlowLayoutPanel
    {
        public StyleStrip()
        {
            Dock = DockStyle.Fill;
            AutoScroll = true;
            FlowDirection = FlowDirection.LeftToRight;
            WrapContents = true;
            Resize += (_, _) => ResizeButtons();
        }

        protected override void OnControlAdded(ControlEventArgs e) { base.OnControlAdded(e); ResizeButtons(); }
        private void ResizeButtons()
        {
            const int columns = 3;
            var spacing = this.ScaleForDpi((int)Math.Round(8d * 2d / 3d));
            var innerWidth = Math.Max(0, ClientSize.Width - Padding.Left - Padding.Right);
            var width = Math.Max(1, (innerWidth - spacing * columns) / columns);
            foreach (Control control in Controls)
                if (control is StyleButton button) button.SetCardWidth(width);
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            var currentY = -AutoScrollPosition.Y;
            AutoScrollPosition = new Point(0, Math.Max(0, currentY - Math.Sign(e.Delta) * this.ScaleForDpi(48)));
        }

    }

    private sealed class StyleButton : Button
    {
        private bool _hovered;
        private IReadOnlyDictionary<string, Color> _colors = new Dictionary<string, Color>();
        private readonly Font _nameFont = new(SystemFonts.MessageBoxFont!.FontFamily, 9, FontStyle.Regular, GraphicsUnit.Point);
        private readonly Font _iconFont = new(SystemIconProvider.IconFontName, 12, FontStyle.Regular, GraphicsUnit.Point);
        private readonly Font _sampleBody;
        private readonly Font _sampleHeading;
        private readonly Font _sampleCode = new(FontFamily.GenericMonospace, 9F);
        private bool _missingFontsPressed;
        public StyleDefinition Style { get; }
        [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)] public bool Selected { get; set; }
        [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)] public bool HasMissingFonts { get; set; }
        public event EventHandler? MissingFontsClick;

        public StyleButton(StyleDefinition style)
        {
            Style = style;
            string[] candidates = style.Id switch
            {
                "sans" or "minimal" => ["Segoe UI"],
                "notebook" => ["LXGW WenKai", "KaiTi", "Comic Sans MS"],
                "magazine" => ["Georgia"],
                "latex" => ["Latin Modern Roman", "CMU Serif", "Times New Roman"],
                "retro-print" => ["KingHwaOldSong", "Huiwen-mincho", "SimSun"],
                _ => ["Times New Roman"],
            };
            _sampleBody = PreviewFont(candidates);
            _sampleHeading = new Font(_sampleBody.FontFamily, 12F, FontStyle.Bold);
            AccessibleName = style.DisplayName;
            FlatStyle = FlatStyle.Flat;
            FlatAppearance.BorderSize = 0;
            SetStyle(ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            ApplyDpiMetrics();
        }

        private static Font PreviewFont(IEnumerable<string> families)
        {
            foreach (var name in families)
            {
                var font = new Font(name, 10F);
                if (string.Equals(font.Name, name, StringComparison.OrdinalIgnoreCase)) return font;
                font.Dispose();
            }
            return new Font(FontFamily.GenericSerif, 10F);
        }

        public void ApplyThemeColors(IReadOnlyDictionary<string, Color> colors) => _colors = colors;
        protected override void OnDpiChangedAfterParent(EventArgs e) { base.OnDpiChangedAfterParent(e); ApplyDpiMetrics(); Invalidate(); }
        protected override void OnMouseEnter(EventArgs e) { _hovered = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hovered = false; Invalidate(); base.OnMouseLeave(e); }
        protected override void OnMouseDown(MouseEventArgs e)
        {
            _missingFontsPressed = e.Button == MouseButtons.Left && IsMissingFontsIconAt(e.Location);
            base.OnMouseDown(e);
        }

        protected override void OnClick(EventArgs e)
        {
            if (_missingFontsPressed)
            {
                _missingFontsPressed = false;
                MissingFontsClick?.Invoke(this, EventArgs.Empty);
                return;
            }
            base.OnClick(e);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Color Get(string key, Color fallback) => _colors.TryGetValue(key, out var value) ? value : fallback;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            e.Graphics.Clear(Parent?.BackColor ?? SystemColors.Control);
            var borderWidth = Selected || _hovered ? ScaleButtonMetric(3) : ScaleButtonMetric(2);
            var content = new Rectangle(ScaleButtonMetric(5), ScaleButtonMetric(5), Width - ScaleButtonMetric(10), Height - ScaleButtonMetric(10));
            var card = Rectangle.Inflate(content, borderWidth, borderWidth);
            using (var background = new SolidBrush(Get("bg-primary", Color.White)))
            using (var path = SidebarGdi.CreateRoundedRect(card, ScaleButtonMetric(8)))
                e.Graphics.FillPath(background, path);
            var border = Selected ? Get("theme-light", Color.DodgerBlue) : _hovered ? Get("bg-selected-hover", Color.Gray) : Get("bg-selected", Color.Gray);
            using (var pen = new Pen(border, borderWidth) { LineJoin = LineJoin.Round })
                SidebarGdi.DrawRoundedRect(e.Graphics, card, ScaleButtonMetric(8), pen);
            using var font = new Font(_nameFont, Selected ? FontStyle.Bold : FontStyle.Regular);
            var primary = Get("text-primary", Color.Black);
            var secondary = Get("text-secondary", Color.Gray);
            void Line(string text, Font face, int y, int height, Color color)
            {
                var line = new Rectangle(content.Left + this.ScaleForDpi(10), content.Top + this.ScaleForDpi(y),
                    Math.Max(1, content.Width - this.ScaleForDpi(20)), this.ScaleForDpi(height));
                TextRenderer.DrawText(e.Graphics, text, face, line, color,
                    TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix);
            }
            Line("MarkLeaf", _sampleHeading, 5, 24, primary);
            Line("山川与湖泊 · Ink & Paper", _sampleBody, 31, 21, primary);
            Line("x = 42", _sampleCode, 54, 19, secondary);
            var textBounds = new Rectangle(content.X, content.Bottom - this.ScaleForDpi(29),
                Math.Max(0, content.Width - (HasMissingFonts ? MissingFontsIconWidth : 0)), this.ScaleForDpi(26));
            TextRenderer.DrawText(e.Graphics, Style.DisplayName, font, textBounds, primary,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
            if (HasMissingFonts)
            {
                TextRenderer.DrawText(
                    e.Graphics,
                    SystemIconProvider.OptionalFontWarningIcon,
                    _iconFont,
                    MissingFontsIconBounds,
                    Color.FromArgb(247, 99, 12),
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
            }
        }

        private int MissingFontsIconWidth => ScaleButtonMetric(26);
        private Rectangle MissingFontsIconBounds => new(
            Width - ScaleButtonMetric(12) - MissingFontsIconWidth,
            Height - this.ScaleForDpi(32),
            MissingFontsIconWidth,
            this.ScaleForDpi(26));
        public bool IsMissingFontsIconAt(Point point) => HasMissingFonts && MissingFontsIconBounds.Contains(point);

        private void ApplyDpiMetrics()
        {
            Size = new Size(ScaleButtonMetric(96), this.ScaleForDpi(120));
            var spacing = ScaleButtonMetric(8);
            Margin = new Padding(0, 0, spacing, spacing);
        }

        public void SetCardWidth(int width) { if (width > 0 && Width != width) Width = width; }
        private int ScaleButtonMetric(int value) => this.ScaleForDpi((int)Math.Round(value * 2d / 3d));
        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                _sampleBody.Dispose();
                _sampleHeading.Dispose();
                _sampleCode.Dispose();
                _nameFont.Dispose();
                _iconFont.Dispose();
            }
            base.Dispose(disposing);
        }
    }

    private sealed class ColorThemeButton : Button
    {
        private bool _hovered;
        private readonly Func<string, Color, Color> _currentColor;
        public ColorTheme Theme { get; }
        [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)] public bool Selected { get; set; }
        [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)] public bool Emphasized { get; set; }
        [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)] public bool Muted { get; set; }
        [DesignerSerializationVisibility(DesignerSerializationVisibility.Hidden)] public bool BoldLabel { get; set; }
        public ColorThemeButton(ColorTheme theme, Func<string, Color, Color> currentColor) { Theme = theme; _currentColor = currentColor; FlatStyle = FlatStyle.Flat; FlatAppearance.BorderSize = 0; Font = new Font(SystemFonts.MessageBoxFont!.FontFamily, 9F, FontStyle.Regular, GraphicsUnit.Point); SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true); ApplyDpiMetrics(); }
        protected override void OnDpiChangedAfterParent(EventArgs e) { base.OnDpiChangedAfterParent(e); ApplyDpiMetrics(); Invalidate(); }
        protected override void OnMouseEnter(EventArgs e) { _hovered = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { _hovered = false; Invalidate(); base.OnMouseLeave(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias; e.Graphics.Clear(Parent?.BackColor ?? SystemColors.Control);
            Color Get(string name, Color fallback)
            {
                var color = Theme.Colors.TryGetValue(name, out var value) ? value : fallback;
                return Muted ? AdjustForMutedTheme(color, Theme.IsDark) : color;
            }
            var highlighted = Selected || Emphasized || _hovered;
            var width = highlighted ? ScaleButtonMetric(3) : ScaleButtonMetric(2);
            var content = new Rectangle(
                ScaleButtonMetric(9),
                ScaleButtonMetric(5),
                Width - ScaleButtonMetric(18),
                ScaleButtonMetric(78));
            var square = Rectangle.Inflate(content, width, width);
            var border = Selected || Emphasized
                ? Get("theme-light", Color.DodgerBlue)
                : highlighted ? Get("bg-selected-hover", Color.Gray) : Get("bg-selected", Color.Gray);
            using (var path = Rounded(square, ScaleButtonMetric(8)))
            {
                var oldClip = e.Graphics.Clip;
                e.Graphics.SetClip(path, CombineMode.Replace);
                var left = content.Width / 3;
                using (var brush = new SolidBrush(Get("bg-secondary", Color.White))) e.Graphics.FillRectangle(brush, square.Left, square.Top, left + width, square.Height);
                using (var brush = new SolidBrush(Get("bg-primary", Color.White))) e.Graphics.FillRectangle(brush, square.Left + left, square.Top, square.Width - left, square.Height);
                using (var brush = new SolidBrush(Get("bg-hover", Color.Gainsboro))) e.Graphics.FillRectangle(brush, square.Left + left, square.Bottom - ScaleButtonMetric(8), square.Width - left, ScaleButtonMetric(8));
                e.Graphics.Clip = oldClip;
                using var pen = new Pen(border, width) { LineJoin = LineJoin.Round };
                e.Graphics.DrawPath(pen, path);
            }
            var leftStart = content.Left + content.Width / 3;
            using (var pen = new Pen(Get("theme-light", Color.DodgerBlue), ScaleButtonMetric(3)) { StartCap = LineCap.Round, EndCap = LineCap.Round }) e.Graphics.DrawLine(pen, content.Left + ScaleButtonMetric(8), content.Top + ScaleButtonMetric(9), content.Left + ScaleButtonMetric(14), content.Top + ScaleButtonMetric(9));
            var lineWidths = new[] { 62, 38, 100, 92, 74 };
            var startX = leftStart + ScaleButtonMetric(8);
            var available = content.Right - ScaleButtonMetric(7) - startX;
            for (var i = 0; i < lineWidths.Length; i++)
            {
                using var pen = new Pen(Get(i == lineWidths.Length - 1 ? "text-secondary" : "text-primary", Color.Gray), ScaleButtonMetric(3)) { StartCap = LineCap.Round, EndCap = LineCap.Round };
                var y = content.Top + ScaleButtonMetric(10 + i * 13);
                e.Graphics.DrawLine(pen, startX, y, startX + available * lineWidths[i] / 100, y);
            }
            var labelColor = Muted ? _currentColor("text-secondary", Color.Gray) : _currentColor("text-primary", Color.Black);
            using var labelFont = BoldLabel ? new Font(Font, FontStyle.Bold) : new Font(Font, FontStyle.Regular);
            TextRenderer.DrawText(e.Graphics, Theme.DisplayName, labelFont, new Rectangle(0, ScaleButtonMetric(94), Width, ScaleButtonMetric(22)), labelColor, TextFormatFlags.HorizontalCenter | TextFormatFlags.Top | TextFormatFlags.EndEllipsis);
        }
        private void ApplyDpiMetrics()
        {
            Size = new Size(ScaleButtonMetric(132), ScaleButtonMetric(122));
            Margin = new Padding(ScaleButtonMetric(4));
        }
        private int ScaleButtonMetric(int value) => this.ScaleForDpi((int)Math.Round(value * 0.8));
        private static Color AdjustForMutedTheme(Color color, bool dark)
        {
            const double amount = 0.38;
            var target = dark ? 0 : 255;
            static int Mix(int value, int target, double amount) => Math.Clamp((int)Math.Round(value + (target - value) * amount), 0, 255);
            return Color.FromArgb(color.A, Mix(color.R, target, amount), Mix(color.G, target, amount), Mix(color.B, target, amount));
        }
        private static GraphicsPath Rounded(Rectangle r, int radius) { var p = new GraphicsPath(); var d = radius * 2; p.AddArc(r.Left, r.Top, d, d, 180, 90); p.AddArc(r.Right - d, r.Top, d, d, 270, 90); p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90); p.AddArc(r.Left, r.Bottom - d, d, d, 90, 90); p.CloseFigure(); return p; }
    }
}
