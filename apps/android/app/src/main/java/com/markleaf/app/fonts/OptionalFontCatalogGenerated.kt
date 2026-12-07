package com.markleaf.app.fonts

// 由 packages/optional-fonts/generate.mjs 生成，请勿手改（OptionalFontCatalogGenerated.kt）。
// 源文件是三端共用的 packages/optional-fonts/catalog.json；改完在仓库根目录运行
// `pnpm gen:optional-fonts` 重新生成，`pnpm check:optional-fonts` 只比对。

/** 三端共用的字体包清单在安卓一侧的落地，内容见 OptionalFontCatalog.Pack。 */
internal const val GENERATED_OPTIONAL_FONT_RELEASE_TAG: String = "1.7.2"

internal val generatedOptionalFontPacks: List<OptionalFontCatalog.Pack> = listOf(
    // CMU Sans/Bright/Concrete、Slanted、Classical Italic 和变宽打字机没有对应的 CSS 描述符：latex.css 的无衬线回退是 Helvetica，Slanted、Classical Italic 又与 Italic 撞描述符。这些字体照样安装（完整性校验要求清单里的文件齐全），只是 css 留空，安卓不为它们生成 @font-face。
    OptionalFontCatalog.Pack(
        id = "computer-modern",
        styleId = "latex",
        displayName = "Computer Modern",
        assetName = "MarkLeaf-fontpack-computer-modern.zip",
        sha256 = "0d98d62459a131271d3bcf8b0a3e7831b49f4487fdd1eeddfef471b97408dc0a",
        licenseName = "SIL Open Font License 1.1",
        licenseUrl = "https://openfontlicense.org/open-font-license-official-text/",
        licenseFileName = "SIL Open Font License.txt",
        files = listOf(
            OptionalFontCatalog.FontFile("CMU Sans Serif", "cmunss.ttf", "CMUSansSerif"),
            OptionalFontCatalog.FontFile("CMU Sans Serif Oblique", "cmunsi.ttf", "CMUSansSerif-Oblique"),
            OptionalFontCatalog.FontFile("CMU Sans Serif Bold", "cmunsx.ttf", "CMUSansSerif-Bold"),
            OptionalFontCatalog.FontFile("CMU Sans Serif Bold Oblique", "cmunso.ttf", "CMUSansSerif-BoldOblique"),
            OptionalFontCatalog.FontFile("CMU Sans Serif Demi Condensed", "cmunssdc.ttf", "CMUSansSerif-DemiCondensed"),
            OptionalFontCatalog.FontFile("CMU Serif Roman", "cmunrm.ttf", "CMUSerif-Roman", families = listOf("CMU Serif", "Computer Modern", "Latin Modern Roman")),
            OptionalFontCatalog.FontFile("CMU Serif Italic", "cmunti.ttf", "CMUSerif-Italic", families = listOf("CMU Serif", "Computer Modern", "Latin Modern Roman"), style = "italic"),
            OptionalFontCatalog.FontFile("CMU Serif Bold", "cmunbx.ttf", "CMUSerif-Bold", families = listOf("CMU Serif", "Computer Modern", "Latin Modern Roman"), weight = "bold"),
            OptionalFontCatalog.FontFile("CMU Serif Bold Italic", "cmunbi.ttf", "CMUSerif-BoldItalic", families = listOf("CMU Serif", "Computer Modern", "Latin Modern Roman"), weight = "bold", style = "italic"),
            OptionalFontCatalog.FontFile("CMU Serif Upright Italic", "cmunui.ttf", "CMUSerif-UprightItalic"),
            OptionalFontCatalog.FontFile("CMU Serif Roman Slanted", "cmunsl.ttf", "CMUSerif-RomanSlanted"),
            OptionalFontCatalog.FontFile("CMU Serif Bold Slanted", "cmunbl.ttf", "CMUSerif-BoldSlanted"),
            OptionalFontCatalog.FontFile("CMU Classical Serif Italic", "cmunci.ttf", "CMUClassicalSerif-Italic"),
            OptionalFontCatalog.FontFile("CMU Typewriter Light", "cmunbtl.ttf", "CMUTypewriter-Light", families = listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"), weight = "300"),
            OptionalFontCatalog.FontFile("CMU Typewriter Light Oblique", "cmunbto.ttf", "CMUTypewriter-LightOblique", families = listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"), weight = "300", style = "italic"),
            OptionalFontCatalog.FontFile("CMU Typewriter Regular", "cmuntt.ttf", "CMUTypewriter-Regular", families = listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono")),
            OptionalFontCatalog.FontFile("CMU Typewriter Italic", "cmunit.ttf", "CMUTypewriter-Italic", families = listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"), style = "italic"),
            OptionalFontCatalog.FontFile("CMU Typewriter Bold", "cmuntb.ttf", "CMUTypewriter-Bold", families = listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"), weight = "bold"),
            OptionalFontCatalog.FontFile("CMU Typewriter Bold Italic", "cmuntx.ttf", "CMUTypewriter-BoldItalic", families = listOf("CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"), weight = "bold", style = "italic"),
            OptionalFontCatalog.FontFile("CMU Typewriter Variable", "cmunvt.ttf", "CMUTypewriterVariable"),
            OptionalFontCatalog.FontFile("CMU Typewriter Variable Italic", "cmunvi.ttf", "CMUTypewriterVariable-Italic"),
            OptionalFontCatalog.FontFile("CMU Bright Roman", "cmunbmr.ttf", "CMUBright-Roman"),
            OptionalFontCatalog.FontFile("CMU Bright Oblique", "cmunbmo.ttf", "CMUBright-Oblique"),
            OptionalFontCatalog.FontFile("CMU Bright SemiBold", "cmunbsr.ttf", "CMUBright-SemiBold"),
            OptionalFontCatalog.FontFile("CMU Bright SemiBold Oblique", "cmunbso.ttf", "CMUBright-SemiBoldOblique"),
            OptionalFontCatalog.FontFile("CMU Concrete Roman", "cmunorm.ttf", "CMUConcrete-Roman"),
            OptionalFontCatalog.FontFile("CMU Concrete Italic", "cmunoti.ttf", "CMUConcrete-Italic"),
            OptionalFontCatalog.FontFile("CMU Concrete Bold", "cmunobx.ttf", "CMUConcrete-Bold"),
            OptionalFontCatalog.FontFile("CMU Concrete Bold Italic", "cmunobi.ttf", "CMUConcrete-BoldItalic"),
        ),
    ),
    OptionalFontCatalog.Pack(
        id = "lxgw-wenkai",
        styleId = "notebook",
        displayName = "霞鹜文楷",
        assetName = "MarkLeaf-fontpack-lxgw-wenkai.zip",
        sha256 = "3b596205423d838ccd0965bfa2c7e8b6ebcb9d9284e1809e234ad1d5f441adef",
        licenseName = "SIL Open Font License 1.1",
        licenseUrl = "https://openfontlicense.org/open-font-license-official-text/",
        licenseFileName = "OFL.txt",
        files = listOf(
            OptionalFontCatalog.FontFile("LXGW WenKai Light", "LXGWWenKai-Light.ttf", "LXGWWenKai-Light", families = listOf("LXGW WenKai", "霞鹜文楷"), weight = "300"),
            OptionalFontCatalog.FontFile("LXGW WenKai Medium", "LXGWWenKai-Medium.ttf", "LXGWWenKai-Medium", families = listOf("LXGW WenKai", "霞鹜文楷"), weight = "500"),
            OptionalFontCatalog.FontFile("LXGW WenKai Regular", "LXGWWenKai-Regular.ttf", "LXGWWenKai-Regular", families = listOf("LXGW WenKai", "霞鹜文楷")),
            OptionalFontCatalog.FontFile("LXGW WenKai Mono Light", "LXGWWenKaiMono-Light.ttf", "LXGWWenKaiMono-Light", families = listOf("LXGW WenKai Mono"), weight = "300"),
            OptionalFontCatalog.FontFile("LXGW WenKai Mono Medium", "LXGWWenKaiMono-Medium.ttf", "LXGWWenKaiMono-Medium", families = listOf("LXGW WenKai Mono"), weight = "500"),
            OptionalFontCatalog.FontFile("LXGW WenKai Mono Regular", "LXGWWenKaiMono-Regular.ttf", "LXGWWenKaiMono-Regular", families = listOf("LXGW WenKai Mono")),
        ),
    ),
    // 这个包里没有随附许可证文件，字体内部也没有许可证字段。授权依据是作者（特里王）在活字库上的「字体授权」页：这几个字体列为免费商用，各字体的发布文章写明可以复制传播、嵌入软件应用，但不得单独或打包出售。站点是单页应用，授权页没有可直达的地址，许可证链接只能指到首页。
    // 文件名、PostScript 名称逐个核对于 1.7.2 的包。归档里的条目名是 GBK 编码且没有 UTF-8 标志，系统的 zip 读取器读不出这些名字，三端都靠自己的归档读取器按字节解码。
    OptionalFontCatalog.Pack(
        id = "old-typeface",
        styleId = "retro-print",
        displayName = "汇文/朝华字体",
        assetName = "MarkLeaf-fontpack-old-typeface.zip",
        sha256 = "9ba9685369fd22f199fc45987f30cc5a44da5b41c4facd002e66ef10e9d997ad",
        licenseName = "活字库免费商用授权（huozi.cool）",
        licenseUrl = "https://huozi.cool/",
        licenseFileName = null,
        files = listOf(
            OptionalFontCatalog.FontFile("朝华标题 A", "朝華標題A.ttf", "ZhaohuaMinA-Bold", families = listOf("ZhaohuaMinA", "朝华标题A"), weight = "bold"),
            OptionalFontCatalog.FontFile("朝华打字机", "朝華打字機.ttf", "ZhaohuaTypeWriter-Light", families = listOf("ZhaohuaTypeWriter", "朝华打字机"), weight = "300"),
            OptionalFontCatalog.FontFile("汇文仿宋 V1.002", "汇文仿宋V1.002.TTF", "HuiwenFangsong-Regular", families = listOf("Huiwen-Fangsong", "汇文仿宋"), weight = "500"),
            OptionalFontCatalog.FontFile("汇文港黑 V1.001", "汇文港黑V1.001.TTF", "HuiwenHKHei-Regular", families = listOf("Huiwen-HKHei", "汇文港黑"), weight = "500"),
            OptionalFontCatalog.FontFile("汇文明朝体", "汇文明朝体.OTF", "Huiwen-mincho", families = listOf("Huiwen-mincho")),
            OptionalFontCatalog.FontFile("汇文正楷 V1.001", "汇文正楷V1.001.TTF", "HuiwenZhengkai-Regular", families = listOf("Huiwen-ZhengKai", "汇文正楷"), weight = "500"),
            OptionalFontCatalog.FontFile("京华老宋体 V3.0", "京華老宋体V3.0.TTF", "KingHwaOldSong", families = listOf("KingHwaOldSong")),
        ),
    ),
)
