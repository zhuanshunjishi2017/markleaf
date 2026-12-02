# 排版投影验收样张

这一段用于检查中文与英文混排时的全局断行效果。MarkLeaf 正在尝试用自研排版引擎处理整段最优断行，而不是让浏览器逐行贪心换行。观察这里的中英边界、标点、数字与英文单词是否能够共同参与两端对齐，同时注意行末是否出现突兀的空白或过度拉伸。我们希望排版结果更接近出版级文本，而不是只把字符填满一行。The quick brown fox jumps over the lazy dog while 1234567890 keeps a long Latin sequence moving across the measure.

中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文English中文  
English中文English中文English中文English中文English中文English中文English。

标点检查：这是一个测试，包含逗号、句号、顿号、冒号、分号、问号、感叹号。它还有（全角括号）、「引号」、《书名号》以及连续标点：），；？！——……。你应当观察这些符号在行首、行末和相邻位置的表现，特别是它们能否保持自然的视觉节奏。

Typography projection is designed to redistribute space across an entire paragraph. A single long paragraph may contain ordinary spaces, multiple consecutive words, punctuation, quoted phrases such as "global optimal line breaking", and numeric values like 3.141592653589793. The goal is to avoid a lonely word at the end of a line while also preventing an overly tight measure.

这一段重复使用相近长度的短语，帮助你在不同窗口宽度下观察行尾稳定性。全局最优断行会同时考虑整段的松紧程度，而不是只看当前行还能容纳多少字符。窗口变窄时，断点会重新分布；窗口变宽时，原本拥挤的行应当获得更自然的呼吸空间。请反复拖动窗口边缘，检查重排是否有明显跳动。

排版引擎的第一阶段只处理普通段落。标题、代码块、公式、图片和表格会保持原有行为，因此这段之后的结构主要用于确认它们没有被误处理。

## 中英混排样例

OpenType MATH 与 CoreText 是两个不同层级的能力。MarkLeaf 当前先解决正文段落的 Knuth–Plass 断行，再逐步处理 CJK 标点压缩、避头尾和悬挂标点。Typography is only one layer of the document experience; editing, search, export, and workspace navigation must remain stable.

## 极端宽度

这一行很长，而且包含很多不同的内容：中文、English、数字 2026、全角标点、半角标点、quoted text、连续词汇、以及 intentionally-supercalifragilisticexpialidocious-like compound terminology。它可以帮助检查窄窗口下的 fallback 与宽窗口下的自然断行。

## 阅读节奏

好的两端对齐不只是让左右边缘齐平。它还需要考虑字间距、词间距、行尾标点、标点压缩和 CJK/Latin 边界。第一阶段的重点是把正文段落的换行决策与导出保持一致；后续阶段会继续细化标点策略和复杂 inline 内容。

## 长 token 与 URL

一个比行宽还窄、但几乎占满整行的链接：它前面的一行凑不满，引擎让这一行右侧留白，链接单独成行，后面的文字照常对齐。

先说结论，然后看这个链接 https://example.com/a/very/long/path/that/keeps/going/forever/and/ever/endless 再继续写几个字，把这一段撑得足够长，长到需要换行才行。

一个真正比行宽还宽的链接：前面同样留白，链接在自己的位置上由浏览器从中间折开，不会横向撑破段落。整段不再退回浏览器原生的逐行换行。

这一段的链接真的比一行还宽 https://example.com/a/very/long/path/that/keeps/going/forever/and/ever/endless/and/more/segments/to/make/it/truly/over/wide/of/course 再继续写几个字，把这一段撑得足够长。

拉丁文里的同一个情形：短词后面紧跟超长 token，短词不再迫使整段回退。

alpha https://example.com/a/very/long/path/that/keeps/going/forever/and/ever/endless/and/more/segments/to/make/it/truly/over/wide/of/course gamma delta

链接出现在段首时，它独占第一行并溢出，后面的文字从第二行起照常两端对齐。

https://example.com/a/very/long/path/that/keeps/going/forever/and/ever/endless/and/more/segments/to/make/it/truly/over/wide/of/course 后面接几个普通的字，看看第二行是怎么开始的。

没有超宽 token 的段落不受影响：下面这段应当像其他段落一样正常两端对齐，没有任何一行留白或折行。

这是对照组，用来确认长 token 的处理没有波及普通段落。中文与 English mixed，标点、数字 2026 和「引号」都应该照常参与断行，每一行都拉伸到行宽。

## 混排：空格承担了多少伸缩

这一段里中文和英文交替出现。当一行需要拉宽时，汉字之间的间隙只能伸一点点，大部分伸缩落在西文空格上，空格可能被拉到两三倍宽，连成一条白色的空隙。这是当前的已知表现：观察这里的空格，判断这样的拉伸是否可以接受。

Markdown 是一种轻量级标记语言，由 John Gruber 在 2004 年创建。它使用纯文本格式编写文档，然后转换成有效的 HTML（HyperText Markup Language）文档。

## 纯中文：零伸缩的断行

下面这段在足够宽的窗口下，每一行都恰好排满，不需要任何字间伸缩；末行不满。拖动窗口宽度时，观察断点怎样重新分布。

天下之患，最不可为者，名为治平无事，而其实有不测之忧。坐观其变，而不为之所，则恐至於不可救；起而强为之，则天下狃於治平之安而不吾信。惟仁人君子豪杰之士，为能出身为天下犯大难，以求成大功；此固非勉强期月之间，而苟以求名之所能也。

## 引号连用

开引号不出现在行末，闭引号不出现在行首；连用的标点（冒号接前引号、句号接后引号）保持为一个单元。

子曰：“参乎，吾道一以贯之。”曾子曰：“唯。”子出，门人问曰：“何谓也？”曾子曰：“夫子之道，忠恕而已矣。”