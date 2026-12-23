# MarkLeaf Changelog

## 1.7.10 — 2026-12-22

### New

- Expanded “Samples” in the Help menu to cover Markdown basics, lists and tasks, tables, images, footnotes and links, alerts, code blocks, formulas, diagrams, YAML basics, YAML advanced, and a Chinese typesetting specimen.
- “Manage Optional Fonts…” can now install the Huiwen/Zhaohua fonts (“汇文/朝华字体”) used by “Print (Letterpress)”. The font pack does not include a license file; the license is the author's free commercial license published on huozi.cool, and the confirmation dialog before installing lists its name.
- You can now customize the page title when exporting HTML. By default, MarkLeaf uses the YAML `title`, the first level-one heading, or the filename, in that order. You can restore the automatic title with one click.
- Added “Follow system” as the default language option.

### Changed

- Sample documents now open as editable files, so you can practice directly in the sample.
- “Adaptive Justification” can now handle content wider than the available width, such as long URLs: an over-wide item takes a line of its own, the line before it may stay short, and the rest of the paragraph is still justified instead of the whole paragraph falling back to normal wrapping.
- The introduction of the Welcome document now matches how it opens: the document is read-only, and to change it and watch the result you turn off “Read-Only Mode” in the View menu. Editable documents to practice on are under “Samples” in the Help menu.
- PDF exports now include the document title in the PDF properties.
- When splitting long images, MarkLeaf tries to keep paragraphs, code blocks, tables, images, and equations intact and avoid leaving headings alone at the bottom. It adds space on both sides of each break.
- Quick Look previews now show full paths for local documents and folders and URLs for web links so you can copy them. Click an internal link to jump to the corresponding heading.
- Improved the layout and typography previews in the “Theme Settings” window.
- Turning off theme syncing with the operating system now keeps the current color theme.
- Large documents open faster because MarkLeaf now processes syntax highlighting, equations, and Mermaid diagrams in batches.
- Redesigned Web (Minimal) with a narrower text column, more space between lines and paragraphs, clearer heading levels, and simpler styling for block quotes, tables, and code blocks.

### Fixed

- Fixed a file requested from Finder or another app with “Open With > MarkLeaf” not opening when the startup action is “Restore Full Session”; only the previous session was shown. The file now opens according to the “When Opening External Files” setting, and the restored tabs are kept.
- Fixed some paragraphs being laid out again and again after their layout had finished.
- Fixed the YAML front matter collapse button showing an unrelated glyph.
- Fixed the list in the “Theme Settings” window jumping to a different scroll position after selecting a color theme or typography style, or when the window regained focus.
- Fixed editor scrollbars turning into wide legacy scrollers that no longer auto-hide on some macOS versions.
- Fixed two-finger pinches on trackpads and touchscreens being mistaken for scrolling.
- Fixed an issue that prevented Chinese IME candidates from being committed after backspacing from plain text to the end of bold text.
- Fixed an issue where code blocks lost their language labels and syntax highlighting when exported to HTML, PDF, or images or when printed.
- Fixed an issue that reversed the order of images when exporting a long document.
- Fixed some table, image, and heading menu items that still appeared in Simplified Chinese in the Traditional Chinese, English, and Japanese interfaces.
- Fixed an issue where Web (Serif) displayed body text in a sans-serif font.
- Fixed an issue where clicking the selected outline heading again did not return to that heading.
- Fixed an issue where switching between source and visual modes after navigating via the outline could change the scroll position and select the wrong heading.
- Fixed an issue where syntax highlighting in code blocks disappeared when switching from source mode back to visual mode.

## 1.7.9 — 2026-11-30

### Changed

- When dragging text to the editor's top or bottom edge, auto-scroll speed now changes progressively based on pointer distance from the edge, avoiding an abrupt jump from slow to fast.
- The status bar Visual / Source mode button now toggles directly on click instead of showing a menu.

### Fixed

- Fixed the theme not updating promptly after switching the system appearance while following the system light/dark setting.
- Fixed editor text drag selections showing different colors while dragging and after release because the native selection and editor highlight were painted together.
- Improved selection cleanup and focus-restoration timing to reduce flicker and duplicate highlighting when a selection is released.
- Fixed local folder links in documents failing to open with Command-click and tooltips incorrectly identifying them as files.

## 1.7.8.5 — 2026-11-6

### New

- Added “Adjust Table Column Widths” with manual column resizing, content-based fitting, and even column distribution.
- Added “Adaptive Justification” to optimize line breaks and spacing based on paragraph content and available width; disabled by default.

### Changed

- “Changelog” now opens in the current window when multi-tab mode is enabled. When multi-tab mode is disabled, it continues to open in a separate window.
- Math rendering assets now load on demand, reducing the script and stylesheet work required during editor startup.
- `Tab` / `Shift+Tab` indentation in code blocks now supports multi-line selections: every covered line gains or loses one indent level at once.

### Fixed

- Fixed deleting one image in a run of consecutive image lines wiping out the whole group with no way to undo.
- Fixed Chinese IME composition leaving pinyin fragments in the document and mis-applying or losing the committed candidate text.
- Fixed the formula rendering going blank briefly when right-clicking a formula.
- Fixed incorrect selection highlighting in the formula source overlay.
- Fixed some paragraphs continuously jumping and reflowing after scrolling, resizing the window, or changing the zoom level.
- Fixed adaptive layout no longer being applied to some English paragraphs, continuous mixed Chinese and English text, and paragraphs containing soft line breaks after editing or pasting.
- Fixed the caret not landing after the inserted indent when pressing `Tab` inside a code block in Visual mode.
- Fixed editor scrollbars keeping stale knob and track colors after switching between light and dark system appearances.
- Fixed editor scrollbars occasionally reverting to wide legacy scrollers after system appearance changes.
- Fixed inserted local images failing to load.
- Fixed QuickLook previews splitting a table when blank lines separated data rows, which dropped subsequent rows. Documents with CRLF line endings are handled as well.

## 1.7.8 — 2026-10-19

### New

- Added a quick-actions bar at the top of the editor context menu for bold, italic, underline, strikethrough, text style, font size, format painter, and clear formatting.
- Added an “Inline common actions” preference that restores the actions as context-menu items and hides the quick-actions bar.
- After updating, the changelog document now opens automatically on the first launch; it opens only once per version.
- Mermaid diagrams can now be saved directly as PNG or SVG images.
- Remote images can be saved locally while preserving the original content and file extension whenever possible.

### Changed

- Unified command meaning, grouping, wording, disabled states, and check states across menu-bar, editor, image, link, footnote, formula, Mermaid, tab, workspace, outline, and status-bar menus.
- Reworked menu opening, closing, submenu switching, and quick-action previewing; opening or canceling a menu no longer changes the selection, document, or undo history.
- Read-only documents can be saved as new copies but cannot overwrite their read-only source files; object menus keep navigation, copy, and view commands.
- “Save All” now includes modified untitled documents in the current window. Canceling or a failure stops the remaining saves without rolling back completed ones.
- Workspace rename, delete, open, close, and reveal logic is safer. Deletion only moves items to Trash, and affected open content remains as a modified copy that can be saved elsewhere.
- Moved the SQL dialect setting into the code formatter window.
- The export window now uses a more compact default size.
- Improved long-document initialization and scrolling layout performance by avoiding whole-document style invalidation while scrolling large documents.
- Separated Mermaid dependency-loading and rendering budgets, so a dependency timeout no longer marks every diagram as failed; explicit retry is supported.
- Sidebar scrollbars now auto-hide, with thumb width and fade timing matching the editor.
- Inline formatting markers are now converted only within a continuous input run.

### Fixed

- Fixed flickering highlights, the highlight collapsing to a single cell on release, and typing failing to replace the selection when dragging from outside a table into it.
- Fixed the highlight retreating to a horizontal rule when a drag crosses it.
- Fixed inaccurate heading or paragraph positioning for outline jumps in source mode.
- Fixed stale chapter-positioning tasks continuing to run after a document or view changed, causing abnormal jumps.
- Fixed format painter failing to apply inline marks across table cells.
- Fixed missing clipboard commands in the table context menu.
- Fixed selection highlights flickering, lingering, or unexpectedly collapsing while opening or closing a context menu.
- Fixed format previews rendering text as white on light backgrounds.
- Fixed missing menu-bar check states, including view modes, paragraph styles, formatting toggles, and the no-tab state.
- Fixed window-local state overwriting shared preferences when multiple windows saved settings concurrently.
- Fixed related settings groups being unexpectedly retained or overwritten while clearing history, resetting preferences, or updating formatter settings.
- Fixed export-preview flashing when changing header settings.
- Fixed print/export host lifecycle issues that could leave processes behind or destabilize previews.

## 1.7.7 — 2026-10-8

### Added

- Added a Quick Look preview extension for Markdown, Markdown variants, and plain-text files in Finder.
- Added Read-only mode, which blocks editing in visual and source modes.
- Added stable reading anchors, so reading positions are more reliable after edits, mode changes, or reopening documents.
- Added an optional external code formatter system that formats whole code blocks and selected code snippets, with keyboard shortcuts and context-menu entries.
- Added an SQL dialect setting so the SQL formatting dialect can be chosen explicitly in Preferences.
- Added automatic update checks that run silently in the background after launch.
- Added an “Open” action to the unsaved-file recovery window, so a recovered document can be edited immediately without being saved first.
- Added `Tab` / `Shift+Tab` indent and outdent support in code blocks.
- Added a Code Block Spell Check option to Markdown behavior settings, disabled by default.
- Added confirmation prompts before destructive actions such as Clear History.

### Changed

- Further adapted Liquid Glass for macOS 26/27 across the title bar, sidebar, tab bar, status bar, Preferences, and selected floating windows.
- Switched sidebar toggle, search, and filter controls to a more native Liquid Glass style, with improved vertical alignment and availability states.
- Refined the editor tab bar appearance, with a clearer capsule style for the selected tab.
- Unified scrollbar widths and overlay styling across the sidebar, floating windows, and editor.
- When “Sync with OS” is turned off, the currently displayed color theme is preserved; later manual theme changes take effect immediately.
- When multi-tab mode is disabled, options that depend on new tabs are disabled and incompatible file-opening choices are rolled back.
- Split visual typography settings into a separate lightweight window and improved alignment for font, appearance, and input controls.
- Regrouped editor options in Preferences for a tidier layout.
- Improved copy semantics, so selection exports preserve task lists, footnote references, footnote definitions, and table cell selections more completely.
- Completed syntax highlighting for declared code-language presets and external formatter languages, and unified their display order.
- Source mode now supports chapter detection and chapter navigation.
- Improved drag-selection highlight performance for long documents and large selections.
- Improved opening performance for very large Markdown documents by reducing full-document parser rescans and batching block formula width measurements.

### Fixed

- Fixed an occasional white flash in the editor when creating a tab.
- Fixed delayed color updates for the title bar, sidebar, status bar, and some controls on first launch or when switching light and dark modes.
- Fixed a manually selected color theme being overwritten by the old theme.
- Fixed the disabled color-theme control not showing the actual active theme while “Sync with OS” was enabled.
- Fixed the overflow menu arrow becoming unclickable when there are many tabs.
- Fixed some status information disappearing or flickering after hiding and showing the sidebar.
- Fixed sidebar search-field vertical alignment and cases where clicking it did not start a search.
- Fixed the workspace search field being incorrectly available when no workspace was open.
- Fixed the titlebar MarkLeaf or filename occasionally starting off-center and jumping on launch.
- Fixed Markdown and plain-text files dragged from Finder not opening.
- Fixed opening a missing document from Open Recent with no tabs open showing no error and leaving an invalid document behind when a new tab was created.
- Fixed unstable highlights, whole-line false highlights, or selections that could not be cleared during long-document drags, Shift+arrow selection, or autoscroll near window edges.
- Fixed copying only the current cell when multiple table cells were selected.
- Fixed table drag selection flickering between text and whole-cell highlights.
- Fixed the cell-selection highlight lingering and flickering after dismissing a context menu opened over a multi-cell table selection, making it impossible to clear by clicking.
- Fixed a large stray highlight tinted by the desktop wallpaper appearing when clicking a block formula.
- Fixed right-clicking inside a drag selection collapsing it to the clicked position.
- Fixed a brief false highlight of preceding text when dragging across boundaries with CJK and Western auto-spacing enabled.
- Fixed inaccurate heading and paragraph positioning, improving reading-position restoration.
- Fixed typing over a selection failing to replace it after dragging to select text.
- Fixed status-bar actions — source mode, zoom, newline and encoding — being sent to the hidden initial tab and silently doing nothing under multi-tab.

## 1.7.6 — 2026-09-12

### Added

- Added Rename to the File menu for the currently opened local file.
- Added modified-state animation in the title bar for non-multi-tab mode.
- Added a Read-only title bar indicator for non-multi-tab mode.

### Changed

- Workspace trees, lists, and search now use `.md` / `.txt`, with matching HTML tag spacing and entity decoding in previews and search.
- Copy HTML now copies source text; ordinary formatted copy still provides both text and HTML.
- Tree and document-list scans now run independently, and cancelled scans are no longer applied after switching or closing a workspace.
- Save and Save All are now disabled automatically when the current file is unmodified or already saved.
- File actions have been removed from the tab context menu; they remain available in the File menu.
- Adjusted the placement of several menu bar items.
- Refined the Preferences window layout in English mode.

### Fixed

- Fixed a refresh loop when expanding folders containing only non-text files such as PDFs, images, or archives.
- Fixed stale web find-bar references that interrupted editor startup and left the document area blank.
- Fixed restored windows not binding file-open requests and dialog ownership, so selecting a file did not load it.
- Fixed a PDF export crash caused by headings that could not be located in the generated PDF text.
- Fixed editor flashing white in dark mode when launching the app, restarting the editor, or creating a new tab.
- Fixed the title bar, tab bar, and status bar not updating together when switching between light and dark themes.
- Fixed auto-hide scrollbars not working in source mode.
- Fixed outline clicks not jumping to the corresponding heading.
- Fixed “Show Outline on the Right” showing as unchecked in the menu while enabled.
- Fixed externally opened files, Open…, and recent files still creating a new tab when the external file open mode is set to Open in the Current Tab.
- Fixed whole-list-item highlight during drag or Shift+Arrow selection and drag autoscroll at window edges in long documents.
- Fixed the modified marker remaining visible after undoing back to saved content.
- Fixed read-only documents remaining renameable from the File menu.
- Fixed pasted content escaping code blocks, inline code, YAML front matter, and footnote definitions.
- Fixed image files dragged in from Finder or other apps not being inserted into the document.

## 1.7.5 — 2026-09-10

### New

- Multiple document tabs in one window.
- Full session restore: the next launch brings back the windows, tabs, cursors, and scroll positions you had before.
- The File menu gains Reveal in Workspace, Copy File Path, Copy Content to Clipboard, Reveal in Finder, and Share, making file actions easier to reach.
- Copy and language controls in the top-right corner of code blocks.
- YAML front matter with format validation, plus basic and advanced sample documents.
- Formula overlay editing and formula numbering, with recognition, rendering, and export for `\(...\)` inline and `\[...\]` block math.
- Mermaid supports default / dark / neutral themes and re-renders after a theme or style change.
- A Markdown Behavior window: configure escaping, exiting blocks on an empty Enter, Shift+Enter hard breaks, code fences, emphasis markers, and list markers.
- Ignore maximum width and Show Code Highlighting preferences; local links inside a document open the target file directly.
- Workspace file previews and full-text search in the sidebar.
- When Opening External Files and When Opening Workspace Files preferences, with automatic de-duplication of repeated opens.
- Rename and move files or folders from the sidebar; open tabs migrate their paths along with them.
- Pagination options such as keeping headings off the bottom of a page and keeping tables on one page.
- A unified Theme Settings window: color themes and typography styles on separate pages, color themes grouped into light and dark with preview swatches, plus follow-system colors, default light and dark themes, add theme, and open theme folder.
- An Install Optional Fonts window; typography styles missing fonts show a notice and a missing-font badge.

### Changed

- The menu bar is reorganized into File / Edit / Insert / Format / View / Help.
- The editor context menu is now regrouped by function and shows your custom shortcuts.
- HTML / PDF export can now embed local images, and long-image export slices automatically.
- Format → Code Block now accepts a custom identifier.
- Editor Focus Mode dims non-current paragraphs proportionally; Typewriter Mode keeps the cursor near 42% of the viewport and no longer forces scrolling in short documents.
- Editor scroll positions survive tab and mode switches.
- Built-in theme identifiers were migrated so older settings map to the new themes.
- The workspace sidebar is wider with denser rows: file names come first and timestamps are more compact.
- Export now supports exporting to images.

### Fixed

- Minimal Mode no longer appears unchecked in the menu after being enabled.
- Source mode no longer lets Editor Focus Mode, Typewriter Mode, or visual insert and format commands run.
- The editor context menu now includes Undo, Redo, and Select All, and shows shortcuts for its commands.
- Source mode now dims whole submenu parents (images, table, Mermaid, paragraph actions, paragraph styles, lists, alerts).
- Copy Content to Clipboard is no longer clickable for an empty document; the File menu, tab context menu, and workspace file context menu now behave consistently.
- Closing every tab no longer closes the window or leaves document status behind.
- Fixed tab drag lift and drop glitches and repeated animation playback.
- Fixed the sidebar empty state, tab selection, and sidebar flicker when revealing in dark themes.
- Fixed text corruption from the underline and literal plus conflict: `C++17`, `i++`, and `++i` are no longer rewritten or swallowed after editing and reopening.
- Fixed block math being converted to inline math too early and digit text around formulas being misread.
- Fixed Mermaid rendering and layout jitter caused by font measurement.
- Fixed the export preview not following the current tab and image export layout and validation problems.
- Fixed the paragraph block handle briefly flashing in the editor when the app launches with Paragraph Block Handle turned off.
- Fixed code blocks rendering highlighted first and then reverting when a document opens with Show Code Highlighting turned off.
## 1.5.1 — 2026-08-29

### New

- Added a "Show Outline on Right" feature so the outline appears in its own panel to the right of the editor.
- Added "Increase List Indent / Decrease List Indent" menu commands.
- Added a "Add a space between CJK text and digits" preference toggle.
- Added a "Welcome" screen to the Help menu that highlights Markleaf's basic features.

### Changed

- Reorganized the layout of some items in the menu bar.
- Improved the time display format for recently edited files.

### Fixed

- Fixed an infinite-recursion crash when clicking the "Outline" tab in the sidebar.
- Fixed "Show Outline on Right" being unclickable and the outline show/hide animation being cut off by repeated layout passes.
- Fixed the status bar still allowing a "Visual"/"Source" mode switch in plain-text mode.
- Fixed footnotes (annotations) losing formatting after saving, changing encoding, or switching modes.
- Fixed inline math formulas being lost during Markdown round-trip conversion.
- Fixed plain-text files still showing Markdown syntax hints.
- Fixed the workspace not restoring a clean unnamed document after the current document was deleted.

## 1.4.0 — 2026-08-28

### New

- Add Check for Updates, which detects the latest GitHub release, downloads the installer, and opens it automatically.
- Add status bar zoom options, clickable to adjust the zoom percentage.
- Add the Show Code Highlighting preference.

### Changed

- Restructure and unify the menu bar across platforms.
- Rename the Diagrams menu to Mermaid.
- Keep Show Code Highlighting, Add Theme, and Open Theme Folder in Preferences only.
- Adjust the default shortcuts for some commands.

### Fixed

- Fix Format Painter occasionally failing to apply.
- Fix the old Paragraph Block Handle text and position lingering after the toggle is turned off.
- Fix trackpad pinch-to-zoom not working.
- Fix Find & Replace leaving a leftover highlight after closing.

## 1.3.2 — 2026-08-25

- Add Mermaid diagram support, with diagrams rendered from ````mermaid` fenced code blocks.
- Fix resizing the window from its left edge unexpectedly revealing a hidden sidebar.
- Fix the sidebar unexpectedly flashing on its first reveal after launching with the sidebar hidden.
- Fix Format Painter occasionally failing to apply.
- Fix bold-italic (`***…***`) being misread when adjacent to CJK text or punctuation, corrupting the document after saving or toggling modes.
- Fix unordered-list bullets or occasionally the entire document remaining highlighted after selecting text in Visual mode and clicking a blank area to clear the selection.
- Improve the Preferences layout across languages.
- Improve editor scrolling performance for smoother navigation in long documents.

## 1.3.1 — 2026-08-22

- Add encoding settings: Preferences can set the default encoding for new files, while the status bar can change the current document encoding immediately and open files using the most suitable encoding.

- Fine-tune the Preferences window layout.
- Turn the Visual control in the status bar into a mode menu.

- Show the version in About using the version number plus build number format.
- Fix the About build number being fixed at 42: it now reads the running app bundle's real version metadata, while the build script uses the Git commit count by default.
- Keep the current document position in view while zooming.
- Position the About window above the center of the current screen, use a more compact layout, show the full GitHub link and copyright details, and refine the copyright color and spacing.

- Move Preferred Han Glyphs into Font Settings.
- Give Simplified Chinese, Traditional Chinese, English, and Japanese Preferences their own stable window widths; switching pages now changes height only, and long English and Japanese labels no longer get clipped.
- Fade auto-hidden scrollbars in and out smoothly, while automatically disabling the animation when the system Reduce Motion setting is enabled.
- Unify Format and Paragraph menu availability: disable Bold, Italic, Underline, and Strikethrough without a selection; allow inline code to be inserted from an input dialog; and apply paragraph commands consistently to the current paragraph or all paragraphs covered by the selection.
- Merge Find and Replace into one Find & Replace entry in both the menu bar and Keyboard Shortcuts, retaining Command-F as the default; replacement controls expand and collapse smoothly in the same window.

- Match the text fields in the block-math, inline-code, and footnote dialogs to the subtly rounded rectangular style used in Preferences, and tighten the gap between the block-math number label and its field; the footnote number supports Esc to revert the current edit and validates immediately when focus leaves the field.
- Fix selecting a rendered LaTeX formula also selecting the text before it.

- Fix Copy and Copy As remaining available when no text is selected.
- Fix text fields in the Find & Replace window not accepting system shortcuts.

- Fix a crash when choosing another folder from the sidebar after a workspace was already open.
- Fix the first sidebar reveal after a hidden-sidebar launch misplacing the empty-workspace message, hiding the Open Folder button, and using the wrong width.

- Fix opening or saving a document unexpectedly revealing a hidden sidebar.

## 1.3.0 — 2026-08-20

### New

- Show folder icons and nearby keyword context in search results; opening a result now exits search and expands and selects the target file in the workspace tree.
- Make the status bar customizable: independently show or hide the sidebar toggle, command status, character count, block type, cursor position, encoding, newline style, source/visual mode toggle, and zoom percentage.
- Make the character count clickable to open detailed document statistics (characters, selected characters, total characters, non-whitespace characters, CJK characters, western words, formulas, code lines, paragraphs, line and column).
- Expand the workspace context menu with New File, New Folder, Copy Path, Show in Finder, Open in New Window, Rename, Delete, Tree/List view switch, sorting, refresh, and close workspace.
- Show the containing folder and modification time in document list mode, with sorting by file name or modification time in ascending or descending order.
- Support dragging .md/.txt/.markdown files from Finder into the workspace, copying them to the target directory.
- Support pressing Return in the workspace tree to open a file or expand/collapse a folder.
- Complete image commands in the context menu and Format menu: Change Image, Resize (100%/75%/90%/50%), Rotate Clockwise, and Save Image As.
- Add Open Read-Only to the File menu.
- Add Clear Paragraph Formatting to the Paragraph menu.
- Add an Auto-Hide Scrollbars option to the Appearance preferences.

### Changed

- MarkLeaf no longer takes over Markdown/plain-text file associations on first launch; it becomes the default editor only after the user explicitly enables the option.
- Separate command feedback from document metrics in the status bar so they no longer overwrite each other; Temporary mode clears after 5 seconds.
- Rework the Custom Status Bar window into a compact layout with consistent alignment and spacing for headings, options, and the command-status display setting.
- Use one Export window for PDF and HTML; the File menu now has a single Export entry while Export with Last Settings remains available.
- Default exports to the active layout style and color theme, with Standard margins. A different theme can still be selected for one export, while Export with Last Settings retains the previously saved theme.
- Search cancellation now stops directory traversal and file reads.

### Fixes

- Fix search results occasionally failing to reveal the target file in the workspace tree.
- Fix the workspace context menu missing new/rename/delete/sort operations.
- Fix Finder drag-and-drop into the workspace being rejected.
- Fix document list mode missing folder/time information and sorting.
- Fix canceled searches continuing to read files and consuming disk and CPU.
- Fix the status bar missing encoding, newline, mode toggle, zoom, and customization.
- Fix excessive empty space, misaligned headings, and an overly wide label-to-popup gap in the Custom Status Bar window.
- Remove the duplicate legacy Export As submenu from the File menu.
- Fix the Export window ignoring the active theme, defaulting to a previously used dark theme, and showing Custom instead of Standard for default margins.
- Fix ⌘A Select All and ⌘C Copy shortcuts not working in read-only mode, and selection not clearing with Esc or on blur, leaving residual highlights.

## 1.2.6 — 2026-08-19

### New

- Add Export with Last Settings to the bottom of the export window, reusing the previous export settings directly.
- Header and footer custom text fields now use a rounded style and appear below the preset popup only when Custom is selected, with other options shifting down smoothly.
- Unify the clipboard commands in the Edit menu and context menus as Cut, Copy, Paste, Paste as Plain Text, and Copy As, automatically disabled based on selection, clipboard content, and read-only state.
- Add footnote support: `[^x]` renders as a superscript reference and `[^x]:` paragraphs as footnote definitions, exported with dedicated structure in HTML/PDF.
- Add Insert Footnote to the Paragraph menu: enter a number and text to insert a reference at the cursor and a definition at the end of the document.
- ⌃-click a footnote reference to jump to its definition, with a clear warning when the definition is missing.
- Add Reset Footnote Number to the footnote definition context menu to rename the label across references and definitions.

### Fixes

- Fix the sidebar collapse animation replaying when opening a new file while the sidebar is hidden.
- Fix dark-theme PDF export leaving the page margin area white while only the content area is dark.
- Fix the export preview flickering and the page-count label disappearing and reappearing on regeneration.

## 1.2.5 — 2026-08-19

### New

- Source mode supports undo and redo, with paste consistently handled as plain text.
- Add Paste as Plain Text (`⌘⇧V`) and unify the copy menu as Copy/Paste As.
- Detect unsafe CommonMark emphasis boundaries in source mode, with options to keep literal markers or convert them to HTML tags; the prompt supports “Don’t show again” and “Learn more”.
- Detect unsafe bold and italic boundaries when generating Markdown and convert them to HTML tags when necessary, preventing exposed asterisk source after reload.
- Restrict the native context menu in read-only documents and disable source-mode editing commands.
- Combine the HTML and PDF export windows, and add Export with Last Settings.
- Persist export settings; PDF export supports headers and footers with title, page, total-page, and custom placeholders.
- Add the light Saltlemon (`saltlemon`) color theme.

### Changes

- Remove the smallest adaptive margin preset and slightly reduce the left/right margins; export dialogs now default to the active style and color theme.
- Render PDF headers and footers with the selected layout style font at 0.875× body size, with 6 mm vertical spacing.
- Remove the body container max-width limit from PDF export so tables can expand to the printable margin width; manual margin edits switch to the custom preset.
- Keep MarkLeaf running in the Dock after the last editor window closes, and reopen an existing window or create a blank one when the Dock icon is clicked.

### Fixes

- Fix empty HTML/rich-text pastes and incorrect caret movement after plain-text pastes in source mode.
- Fix caret jumps when typing full-width symbols, letters, or digits in visual mode.
- Fix images becoming blank or losing their image data when copied and pasted again.
- Fix the theme not applying immediately after confirming the follow-system-color-mode preference.
- Fix front-end editing menus and editing commands remaining available in read-only mode.
- Fix PDF headers/footers ignoring the selected layout font and tables failing to fill the available printable width.
- Reduce the macOS Dock icon artwork safe area so MarkLeaf matches the visual size of neighboring applications.

## 1.2.4 — 2026-08-17

### New

- Add table and image captions: table captions appear above the table and image captions below the image, both centered; right-click the table or image to edit the caption, with inline bold, italic, and strikethrough formatting.
- Add numbering to block formulas (e.g., 1 or 1.1): set the number when editing a formula, and it renders right-aligned.

### Changes

- In the LaTeX layout style, `## *text*` (italic level-2 heading) is treated as an author/contact line and rendered as centered body text.

### Fixes

- Fix editor initialization failing and most menus being disabled when loading documents with multiple table captions.
- Fix table/image captions rendering with inconsistent color and size between the editor and exports.

## 1.2.3 — 2026-08-16

### New

- The export dialog now supports both PDF and HTML with a live preview: review the layout and adjust paper, orientation, margins (including custom margins), style, and color scheme before exporting.

### Fixes & Improvements

- Fix long formulas overflowing or being clipped in PDF export.
- Fix the app crashing when switching the interface language to English.

## 1.2.2 — 2026-08-15

### New

- Export PDF now saves directly to the chosen location without opening the system print panel.
- Add a Print… command (⌘P) that prints the current document through the system print panel with a forced light background and dark text.
- The Shortcuts window now supports custom shortcuts that apply immediately and persist.

### Fixes & Improvements

- Focus Mode now uses ⌘⇧F instead of F11 to avoid conflicting with Show Desktop.
- Fix the Shortcuts window opening with a collapsed, strip-shaped layout.
- Fix Clear in the Shortcuts window not removing the current shortcut.
- Fix the font settings window opening larger than its content.
- Fix bullet, ordered, and task lists in the Paragraph menu not applying formatting.
- Fix heading menu items showing a duplicated “级” character (e.g., “一级级标题”).
- Fix paragraph block handles not showing and format painter not working inside lists.
- Fix an app crash when clicking “Cancel” in the system print panel.
- Fix the overly wide gap between line numbers and text in source mode when the sidebar is closed.

## 1.2.0 — 2026-08-14

### New

- Add LaTeX math formulas: inline `$...$` and block `$$...$$`, rendered with KaTeX as you type.
- Add “Block Math” to the Paragraph menu and “Inline Math” to the Format menu; wrap the selection directly or prompt for LaTeX input.
- The formula context menu supports editing, inline/block conversion, and deletion.
- The context menu now adapts to context: source mode, tables, formulas, code blocks, and headings each show relevant actions.
- The changelog now opens in a new read-only window, so it never replaces the current document, cannot be edited by accident, and never triggers save prompts.
- Export HTML/PDF with math rendering (self-contained KaTeX CSS/fonts, woff2 only to keep size small).

### Fixes & Improvements

- Restore the visible I-beam caret in source mode.
- Plain-text (.txt) documents stay in source mode, and the View > Source Mode menu item is disabled for them.
- Fix the custom-table dialog flashing and closing from the Insert Table menu; align the row/column labels with their input fields.
- Slightly increase the sidebar search field height.
- Restore the recovery window’s Discard All / Discard Selected buttons to the default white button style.
- Export PDF through the system print panel, so you can fully adjust paper size, orientation, and margins before saving as PDF.

### Changes

- Print styles respect the max-width setting; PDF tables size to their content.

## 1.1.7 — 2026-08-13

- Search workspace Markdown/TXT files by name or content, and filter outline headings from the sidebar.
- Add a paragraph block handle with native block actions and insert-before/after commands.
- Align task-list checkboxes with the theme accent color and use Yu Mincho/Yu Gothic for Japanese printing.

## 1.1.6 — 2026-08-12

- Configure externally opened files to open in new windows or the current window, activating an already-open file instead of duplicating it.
- Prompt to save, discard/delete, or cancel when closing, replacing, or quitting with modified documents; auto-save only under the relevant setting and only after a successful write.
- Add a one-shot Format Painter to the Format menu and the editor context menu.
- Provide complete localized Markdown changelogs in four interface languages.
- Localize the recovery dialog completely.
- Align the Outline font size and gray selection background with the Workspace.
- Make the Outline selection appear on the first click.
- Preserve the active Preferences page and frame when changing language.

## 1.1.5 — 2026-08-12

- Add a “CJK-first font” preference for Simplified Chinese, Traditional Chinese, Japanese, and Korean glyphs.
- Add Focus Mode to the View menu: F11 enters, Esc exits.
- Merge editor font options into a dedicated Font Settings dialog.
- Add Source Han/Noto CJK font fallbacks to serif and sans-serif styles.
- Align the Outline font size and gray selection shadow with Workspace.
- Update the Morandi theme page background color.

## 1.1.4 — 2026-08-11

- Set separate default themes for light and dark modes.
- Drag to move items within the Workspace, or drag to Finder to copy.
- Restore sidebar expansion state and the active tab.
- Open files on mouse release to avoid conflicts with dragging.
- Refresh the native UI immediately after switching languages.

## 1.1.3 — 2026-08-10

- Fix editor scrollbars being too thick and ignoring the theme when auto-hide is off.
- Fix a white flash when the editor finishes loading in dark mode.
- Automatically clean up logs older than 7 days on quit.
- Add the What’s New menu (opens inside the editor window).
