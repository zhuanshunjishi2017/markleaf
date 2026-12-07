namespace MarkLeaf.Services.OptionalFonts;

// 由 packages/optional-fonts/generate.mjs 生成，请勿手改（OptionalFontCatalog.Generated.cs）。
// 源文件是三端共用的 packages/optional-fonts/catalog.json；改完在仓库根目录运行
// `pnpm gen:optional-fonts` 重新生成，`pnpm check:optional-fonts` 只比对。

internal static partial class OptionalFontCatalog
{
    /// <summary>字体包资产所在的 Release。</summary>
    public const string ReleaseTag = "1.7.2";

    public static readonly IReadOnlyList<OptionalFontPack> Packs =
    [
        // CMU Sans/Bright/Concrete、Slanted、Classical Italic 和变宽打字机没有对应的 CSS 描述符：latex.css 的无衬线回退是 Helvetica，Slanted、Classical Italic 又与 Italic 撞描述符。这些字体照样安装（完整性校验要求清单里的文件齐全），只是 css 留空，安卓不为它们生成 @font-face。
        new OptionalFontPack("computer-modern", "latex", "Computer Modern", "MarkLeaf-fontpack-computer-modern.zip",
            "0d98d62459a131271d3bcf8b0a3e7831b49f4487fdd1eeddfef471b97408dc0a", new OptionalFontLicense("SIL Open Font License 1.1", "https://openfontlicense.org/open-font-license-official-text/", "SIL Open Font License.txt"),
            [
                new OptionalFontFile("CMU Sans Serif", "cmunss.ttf", ["CMUSansSerif"]),
                new OptionalFontFile("CMU Sans Serif Oblique", "cmunsi.ttf", ["CMUSansSerif-Oblique"]),
                new OptionalFontFile("CMU Sans Serif Bold", "cmunsx.ttf", ["CMUSansSerif-Bold"]),
                new OptionalFontFile("CMU Sans Serif Bold Oblique", "cmunso.ttf", ["CMUSansSerif-BoldOblique"]),
                new OptionalFontFile("CMU Sans Serif Demi Condensed", "cmunssdc.ttf", ["CMUSansSerif-DemiCondensed"]),
                new OptionalFontFile("CMU Serif Roman", "cmunrm.ttf", ["CMUSerif-Roman"]),
                new OptionalFontFile("CMU Serif Italic", "cmunti.ttf", ["CMUSerif-Italic"]),
                new OptionalFontFile("CMU Serif Bold", "cmunbx.ttf", ["CMUSerif-Bold"]),
                new OptionalFontFile("CMU Serif Bold Italic", "cmunbi.ttf", ["CMUSerif-BoldItalic"]),
                new OptionalFontFile("CMU Serif Upright Italic", "cmunui.ttf", ["CMUSerif-UprightItalic"]),
                new OptionalFontFile("CMU Serif Roman Slanted", "cmunsl.ttf", ["CMUSerif-RomanSlanted"]),
                new OptionalFontFile("CMU Serif Bold Slanted", "cmunbl.ttf", ["CMUSerif-BoldSlanted"]),
                new OptionalFontFile("CMU Classical Serif Italic", "cmunci.ttf", ["CMUClassicalSerif-Italic"]),
                new OptionalFontFile("CMU Typewriter Light", "cmunbtl.ttf", ["CMUTypewriter-Light"]),
                new OptionalFontFile("CMU Typewriter Light Oblique", "cmunbto.ttf", ["CMUTypewriter-LightOblique"]),
                new OptionalFontFile("CMU Typewriter Regular", "cmuntt.ttf", ["CMUTypewriter-Regular"]),
                new OptionalFontFile("CMU Typewriter Italic", "cmunit.ttf", ["CMUTypewriter-Italic"]),
                new OptionalFontFile("CMU Typewriter Bold", "cmuntb.ttf", ["CMUTypewriter-Bold"]),
                new OptionalFontFile("CMU Typewriter Bold Italic", "cmuntx.ttf", ["CMUTypewriter-BoldItalic"]),
                new OptionalFontFile("CMU Typewriter Variable", "cmunvt.ttf", ["CMUTypewriterVariable"]),
                new OptionalFontFile("CMU Typewriter Variable Italic", "cmunvi.ttf", ["CMUTypewriterVariable-Italic"]),
                new OptionalFontFile("CMU Bright Roman", "cmunbmr.ttf", ["CMUBright-Roman"]),
                new OptionalFontFile("CMU Bright Oblique", "cmunbmo.ttf", ["CMUBright-Oblique"]),
                new OptionalFontFile("CMU Bright SemiBold", "cmunbsr.ttf", ["CMUBright-SemiBold"]),
                new OptionalFontFile("CMU Bright SemiBold Oblique", "cmunbso.ttf", ["CMUBright-SemiBoldOblique"]),
                new OptionalFontFile("CMU Concrete Roman", "cmunorm.ttf", ["CMUConcrete-Roman"]),
                new OptionalFontFile("CMU Concrete Italic", "cmunoti.ttf", ["CMUConcrete-Italic"]),
                new OptionalFontFile("CMU Concrete Bold", "cmunobx.ttf", ["CMUConcrete-Bold"]),
                new OptionalFontFile("CMU Concrete Bold Italic", "cmunobi.ttf", ["CMUConcrete-BoldItalic"]),
            ]),
        new OptionalFontPack("lxgw-wenkai", "notebook", "霞鹜文楷", "MarkLeaf-fontpack-lxgw-wenkai.zip",
            "3b596205423d838ccd0965bfa2c7e8b6ebcb9d9284e1809e234ad1d5f441adef", new OptionalFontLicense("SIL Open Font License 1.1", "https://openfontlicense.org/open-font-license-official-text/", "OFL.txt"),
            [
                new OptionalFontFile("LXGW WenKai Light", "LXGWWenKai-Light.ttf", ["LXGWWenKai-Light"]),
                new OptionalFontFile("LXGW WenKai Medium", "LXGWWenKai-Medium.ttf", ["LXGWWenKai-Medium"]),
                new OptionalFontFile("LXGW WenKai Regular", "LXGWWenKai-Regular.ttf", ["LXGWWenKai-Regular"]),
                new OptionalFontFile("LXGW WenKai Mono Light", "LXGWWenKaiMono-Light.ttf", ["LXGWWenKaiMono-Light"]),
                new OptionalFontFile("LXGW WenKai Mono Medium", "LXGWWenKaiMono-Medium.ttf", ["LXGWWenKaiMono-Medium"]),
                new OptionalFontFile("LXGW WenKai Mono Regular", "LXGWWenKaiMono-Regular.ttf", ["LXGWWenKaiMono-Regular"]),
            ]),
        // 这个包里没有随附许可证文件，字体内部也没有许可证字段。授权依据是作者（特里王）在活字库上的「字体授权」页：这几个字体列为免费商用，各字体的发布文章写明可以复制传播、嵌入软件应用，但不得单独或打包出售。站点是单页应用，授权页没有可直达的地址，许可证链接只能指到首页。
        // 文件名、PostScript 名称逐个核对于 1.7.2 的包。归档里的条目名是 GBK 编码且没有 UTF-8 标志，系统的 zip 读取器读不出这些名字，三端都靠自己的归档读取器按字节解码。
        new OptionalFontPack("old-typeface", "retro-print", "汇文/朝华字体", "MarkLeaf-fontpack-old-typeface.zip",
            "9ba9685369fd22f199fc45987f30cc5a44da5b41c4facd002e66ef10e9d997ad", new OptionalFontLicense("活字库免费商用授权（huozi.cool）", "https://huozi.cool/", null),
            [
                new OptionalFontFile("朝华标题 A", "朝華標題A.ttf", ["ZhaohuaMinA-Bold"]),
                new OptionalFontFile("朝华打字机", "朝華打字機.ttf", ["ZhaohuaTypeWriter-Light"]),
                new OptionalFontFile("汇文仿宋 V1.002", "汇文仿宋V1.002.TTF", ["HuiwenFangsong-Regular"]),
                new OptionalFontFile("汇文港黑 V1.001", "汇文港黑V1.001.TTF", ["HuiwenHKHei-Regular"]),
                new OptionalFontFile("汇文明朝体", "汇文明朝体.OTF", ["Huiwen-mincho"]),
                new OptionalFontFile("汇文正楷 V1.001", "汇文正楷V1.001.TTF", ["HuiwenZhengkai-Regular"]),
                new OptionalFontFile("京华老宋体 V3.0", "京華老宋体V3.0.TTF", ["KingHwaOldSong"]),
            ])
    ];
}
