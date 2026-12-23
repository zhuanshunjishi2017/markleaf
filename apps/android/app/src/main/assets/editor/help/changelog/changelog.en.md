# MarkLeaf Changelog

## 1.7.10 — 2026-12-22

### New

- The “Help” menu now has the entries from the desktop Help menu: “Welcome”, “Changelog”, “Samples”, “Learn Markdown…”, “Online Help”, “Manage Optional Fonts…” and “Check for Updates…”.
- The Welcome document and the changelog now open read-only. There are 12 sample documents, ordered from basic to advanced; they open as editable documents so you can practice directly in the sample.
- Added “Check for Updates…”. If you turn on “Check for updates automatically” in Preferences, MarkLeaf checks silently once after each launch. When a new version is found, you can download and install it from within the app, or skip that version.
- Added the “LaTeX” and “Print (Letterpress)” typography styles. Computer Modern, used by “LaTeX”, and LXGW WenKai, used by “Notebook”, can be downloaded and uninstalled with “Manage Optional Fonts…”. These fonts work only inside MarkLeaf and are not installed system-wide. Until they are installed, the matching typography styles in Preferences are marked “Missing fonts”. The Huiwen/Zhaohua fonts required by “Print (Letterpress)” can be downloaded and uninstalled there as well.
- Read-only documents now show a “Read-Only” marker to the right of the file name.
- Switching documents now has a short transition animation: the old document fades out, the new one fades in once it has loaded, and the file name in the top bar changes with it.
- You can now customize the page title when exporting HTML. By default, MarkLeaf uses the YAML `title`, the first level-one heading, or the filename, in that order. You can restore the automatic title with one click.
- Documents that exceed the maximum image height are now split into sequentially numbered images. MarkLeaf tries to keep paragraphs, code blocks, tables, images, and equations intact and adds space on both sides of each break.
- Added “Paragraph Focus Mode”, “Typewriter Mode”, “Minimal Mode” and “Theme Settings…” to the “View” menu.
- You can now toggle syntax highlighting and theme syncing with the operating system directly from the “View” menu.
- Added “Print…” and “Reveal in Workspace” to the “File” menu. You can print documents using the Android print service.
- The “Format” menu now lets you raise or lower heading levels and remove alert formatting.
- Added “Follow system” as the default language option.
- You can now import custom CSS color themes.
- You can now choose separate default light and dark themes in “Theme Settings”.

### Changed

- “Close Current Document” now returns to a blank untitled document, the same as at startup. The Welcome document is now opened from the Help menu.
- A long file name is now truncated in the top bar instead of pushing the quick actions on the right off the screen.
- Updated the “About MarkLeaf” dialog layout to show the version, build number, authors, and a link to the GitHub repository.
- In Visual Settings, “Justify Latin Text” is now called “Adaptive Justification” and is off by default. If you never touched this switch, the line breaks and spacing of your paragraphs will change once after the upgrade.
- “Adaptive Justification” can now handle content wider than the available width, such as long URLs: an over-wide item takes a line of its own, the line before it may stay short, and the rest of the paragraph is still justified instead of the whole paragraph falling back to normal wrapping.
- The top bar, sidebar, status bar, menus, dialogs and paragraph handles now follow the document’s color theme.
- Regrouped and reordered some menu items.
- Menu checkmarks now show the current paragraph style, list type, alert type and table alignment. Adjusted the spacing between checkmarks and labels.
- “Share” now sends a Markdown file through the Android share sheet, including your latest unsaved changes.
- In “Manage Optional Fonts”, you can now install or uninstall individual font packs or install all missing fonts at once.
- Improved previews of color themes and typography styles.
- Moved “Preferences” from the “More” menu to the “File” menu.
- Large documents open faster because MarkLeaf now processes syntax highlighting, equations, and Mermaid diagrams in batches.
- Redesigned the “Minimal” typography style with a narrower text column, more space between lines and paragraphs, clearer heading levels, and simpler styling for block quotes, tables, and code blocks.

### Fixed

- Fixed a read-only document becoming editable after the editor crashed and the document was restored, while Read-Only Mode stayed checked in the menu.
- Fixed a recovered untitled document being impossible to save when the document shown before it was read-only.
- Fixed the top bar showing an internal ID instead of the file name after opening a document from the Downloads folder through the system file picker, or after saving with “Save As…”.
- Fixed recently typed content in a new document being impossible to recover from “Recover Unsaved Documents…” when the document was closed, or replaced by another one, before a recovery snapshot had been written.
- Fixed the YAML front matter toggle icon showing up as an unrelated symbol.
- Fixed some paragraphs being laid out again and again after their layout had finished.
- Fixed an issue where code blocks lost their language labels and syntax highlighting when exported to HTML, PDF, or images or when printed.
- Fixed an issue where “Share” and “Copy File Contents” could be disabled after creating, opening or restoring a document.
- Fixed an issue where switching between source and visual modes after navigating via the outline could change the scroll position and select the wrong heading.
- Fixed an issue where syntax highlighting in code blocks disappeared when switching from source mode back to visual mode.

## 1.7.9 — 2026-11-30

### New

- First release of MarkLeaf for Android. It shares the desktop editing engine: you can switch between visual editing and “Source Mode”, and tables, formulas, Mermaid diagrams, code blocks, alerts, footnotes and YAML front matter are supported.
- Open a single file or a whole folder through the system file picker, and browse the workspace's files and the outline in the sidebar drawer. Documents can also be opened with “Open Read-Only…”.
- The top menu bar offers the File, Edit, Insert, Format and View actions of the desktop version, and long-pressing an entry in the sidebar lets you rename, delete or share it. The quick actions in the top bar can be changed in Preferences; by default they are “Undo”, “Redo” and “Save”.
- Preferences cover the color theme, typography style, fonts, status bar and Markdown behavior. The interface language can be Simplified Chinese, Traditional Chinese, English or Japanese.
- Snapshots of unsaved content are written at regular intervals, so you can get your work back from “Recover Unsaved Documents…” after the app quits unexpectedly. UTF-8, UTF-16 and GBK encodings are detected automatically when a file is opened.
- Documents can be exported as HTML and PDF (with a paged preview), shared, or copied as text. With an external keyboard, Ctrl+S, Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y and Ctrl+F work.
