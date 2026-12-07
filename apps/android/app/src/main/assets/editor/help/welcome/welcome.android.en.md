# Welcome to MarkLeaf

MarkLeaf is a Markdown editor focused on writing and typography. This document opens read-only and walks you through the everyday features. To change anything here and watch the result, turn off Read-Only Mode in the View menu.

## Start writing

1. Open the File menu at the top and choose New > Markdown Document.
2. Tap Source/Visual in the status bar to switch between the two modes.
3. Choose Save in the File menu. The first save asks for a file name and location.
4. Tap ☰ in the top-left corner to open the sidebar, then choose Open Folder… to set up a workspace. You can then browse, search, and manage documents in one place.

| Action | Where |
| --- | --- |
| New document | File menu › New |
| Open a document | File menu › Open File… |
| Save a document | File menu › Save |
| Find and replace | Edit menu › Find & Replace |
| Undo and redo | Edit menu, or the quick buttons in the top bar |
| Source mode | View menu › Source Mode, or Source/Visual in the status bar |

## Markdown basics

### Headings and the outline

In Source mode, use `#` characters to create headings:

```markdown
# Heading 1
## Heading 2
### Heading 3
```

Headings appear automatically in the outline. Open the Outline tab in the sidebar and tap an item to jump to that section.

### Inline formatting

- `**bold**` becomes **bold**
- `*italic*` becomes *italic*
- ~~strikethrough~~ becomes ~~strikethrough~~
- `` `inline code` `` becomes `inline code`
- Underline, links, and the Format Painter are also available

Select some text and a toolbar appears at the bottom. The Format menu has the same styles.

### Lists

1. Write the content
2. Review the formatting
3. Save and export

- [x] Open MarkLeaf
- [ ] Create your first document
- [ ] Try exporting to HTML or PDF

When the caret is in a list item, use Increase List Indent and Decrease List Indent under List in the Format menu. With a keyboard connected, `Tab` and `Shift+Tab` work too.

### Quotes and code blocks

> A good tool lets you see your content rather than the tool itself.

```swift
let message = "Hello, MarkLeaf!"
print(message)
```

## Rich content

### Math

Write inline math as `$E=mc^2$` to render $E=mc^2$.

Longer equations can stand on their own:

$$\int_{-\infty}^{+\infty} e^{-x^2}\,dx=\sqrt{\pi}$$

### Footnotes

A closed reference in body text is rendered as a superscript[^1]. Tap a footnote number to jump to its definition, then tap the arrow in front of the definition to jump back.

[^1]: Footnotes support **bold**, *italic*, ~~strikethrough~~, `inline code`, [links](https://github.com/zhuanshunjishi2017/markleaf), and inline math such as $x^2+y^2$.

### Mermaid diagrams

```mermaid
flowchart LR
    A[Start writing] --> B[Organize]
    B --> C[Review]
    C --> D[Save or export]
```

### Tables

| Feature | Purpose |
| --- | --- |
| Visual editing | Focus on content without handling every marker |
| Source editing | Control the Markdown text precisely |
| Workspace | Manage documents in the same folder |
| Outline | Browse the structure and jump quickly |

## Make it yours

Preferences… in the More menu is where you change the typography style, color theme, font size, and line height. The View menu has zoom and Read-Only Mode.

The status bar can show the line and column, the current block type, the file encoding, line endings, the editing mode, and word count. Choose which of these appear from the status bar options in Preferences….

Choose New in the File menu to start writing, or keep editing it to try the features above.
