# MarkLeaf Changelog

## Version: v1.7.10

Updated: 2026-12-22

### New

- Expanded "Sample Documents" in the Help menu to cover Markdown basics, lists and tasks, tables, images, footnotes and links, alerts, code blocks, formulas, diagrams, YAML basics, YAML advanced, and a Chinese typesetting specimen.
- Added three shortcuts: New Plain Text File (Ctrl+Alt+N), Export Document (Ctrl+Shift+E), and Apply Format Painter (Ctrl+Alt+V).
- The "Manage Optional Fonts" window adds "Uninstall Selected" and "View License". Before anything is downloaded, MarkLeaf lists the license of each selected font pack and asks you to confirm. Uninstalling removes only the fonts MarkLeaf installed; fonts that were already on the system are left alone.
- When the current typography style is missing a font pack, the "Manage Optional Fonts" window now points out which one.
- You can now customize the page title when exporting HTML. By default, MarkLeaf uses the YAML `title`, the first level-one heading, or the filename, in that order. You can restore the automatic title with one click.
- Added “Follow system” as the default language option.
- You can now choose separate default light and dark themes in “Theme Settings”.

### Changed

- Sample documents now open as editable files, so you can practice directly in the sample.
- "Adaptive Justification" can now handle content wider than the available width, such as long URLs: an over-wide item takes a line of its own, the line before it may stay short, and the rest of the paragraph is still justified instead of the whole paragraph falling back to normal wrapping.
- These default shortcuts changed: Paragraph Ctrl+Shift+0, Inline Code Ctrl+Alt+`, Inline Formula Ctrl+Alt+M, Source Mode Ctrl+Alt+U, Zoom In Ctrl+=, Zoom Out Ctrl+-, Reset Zoom Ctrl+0, Close Folder Ctrl+Alt+Q, Insert Footnote Ctrl+Alt+F, Promote Heading Ctrl+Alt+., Demote Heading Ctrl+Alt+,, Minimal Mode Ctrl+Shift+F.
- With the "Use owner-drawn menu bar" style, clicking the menu bar now opens drop-down menus in the same modern style as "Show menu in tab bar".
- Removed the "Owner-draw only in dark themes" menu style. Users who had selected it are switched to "Use owner-drawn menu bar"; other menu styles are unaffected.
- The tables in the "Code Formatters", "MarkLeaf Keyboard Shortcuts" and "Manage Optional Fonts" windows now share one style.
- Font files that are still in use at uninstall time and cannot be removed right away are deleted the next time MarkLeaf starts.
- The Welcome document now opens read-only.
- When splitting long images, MarkLeaf tries to keep paragraphs, code blocks, tables, images, and equations intact and avoid leaving headings alone at the bottom. It adds space on both sides of each break.
- Improved the layout and typography previews in the “Theme Settings” window.
- Turning off “Follow system color mode” now keeps the current color theme.
- Standardized the names of the options in the “Copy As” submenu.
- Large documents open faster because MarkLeaf now processes syntax highlighting, equations, and Mermaid diagrams in batches.
- Redesigned Web (Minimal) with a narrower text column, more space between lines and paragraphs, clearer heading levels, and simpler styling for block quotes, tables, and code blocks.
- Added a vertical divider to group related buttons in the context menu’s quick actions toolbar.

### Fixed

- Fixed some paragraphs being laid out again and again after their layout had finished.
- Fixed the Huiwen/Zhaohua fonts used by the "印刷品(铅字排印)" style: installing them reported success, but none of the fonts were actually installed. The file names inside the font pack are GBK-encoded, and the old extraction could not read them.
- Fixed the missing-font marks on the typography styles in "Theme Settings" not updating after installing or uninstalling fonts from that window, until "Theme Settings" was reopened.
- Fixed an issue where code blocks lost their language labels and syntax highlighting when exported to HTML, PDF, or images.
- Fixed an issue where the sidebar could open too narrow on high-DPI displays instead of restoring its saved width.
- Fixed an issue where automatic updates could switch between installers with and without the bundled .NET runtime.
- Fixed a missing warning when importing an invalid color theme file.
- Fixed an issue where switching between source and visual modes after navigating via the outline could change the scroll position and select the wrong heading.
- Fixed an issue where syntax highlighting in code blocks disappeared when switching from source mode back to visual mode.

## Version: v1.7.9

Updated: 2026-11-30

### New

- The editor now scrolls automatically when you drag a text selection to its top or bottom edge, making it easier to select content outside the current view.

### Fixed

- Fixed local folder links in documents failing to open with Ctrl-click and tooltips incorrectly identifying them as files.
- Fixed the status bar, sidebar width and splitter minimum widths not following a change in system display scaling.
- Fixed a crash that could leave the window blank when switching from a high scaling level back to a lower one.
- Fixed oversized header icons and section tabs, and irregular option spacing, in the settings window after changing scaling while it was open.
- Fixed some settings options wrapping and drop-down lists rendering incorrectly at high scaling levels.
- Fixed the "Workspace" and "Outline" tabs overlapping the search bar at the top of the sidebar after a scaling change.

[Earlier releases and full history (Simplified Chinese)](changelog.md)
