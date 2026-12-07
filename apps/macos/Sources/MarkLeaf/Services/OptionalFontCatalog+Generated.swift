import Foundation

// 由 packages/optional-fonts/generate.mjs 生成，请勿手改（OptionalFontCatalog+Generated.swift）。
// 源文件是三端共用的 packages/optional-fonts/catalog.json；改完在仓库根目录运行
// `pnpm gen:optional-fonts` 重新生成，`pnpm check:optional-fonts` 只比对。

extension OptionalFontCatalog {
    /// 字体包资产所在的 Release。
    static let releaseTag = "1.7.2"

    static let packs: [OptionalFontPack] = [
        // CMU Sans/Bright/Concrete、Slanted、Classical Italic 和变宽打字机没有对应的 CSS 描述符：latex.css 的无衬线回退是 Helvetica，Slanted、Classical Italic 又与 Italic 撞描述符。这些字体照样安装（完整性校验要求清单里的文件齐全），只是 css 留空，安卓不为它们生成 @font-face。
        OptionalFontPack(
            id: "computer-modern",
            styleID: "latex",
            displayName: "Computer Modern",
            assetName: "MarkLeaf-fontpack-computer-modern.zip",
            sha256: "0d98d62459a131271d3bcf8b0a3e7831b49f4487fdd1eeddfef471b97408dc0a",
            licenseName: "SIL Open Font License 1.1",
            licenseURL: URL(string: "https://openfontlicense.org/open-font-license-official-text/")!,
            licenseFileName: "SIL Open Font License.txt",
            files: [
                OptionalFontFile(displayName: "CMU Sans Serif", fileName: "cmunss.ttf", postScriptNames: ["CMUSansSerif"]),
                OptionalFontFile(displayName: "CMU Sans Serif Oblique", fileName: "cmunsi.ttf", postScriptNames: ["CMUSansSerif-Oblique"]),
                OptionalFontFile(displayName: "CMU Sans Serif Bold", fileName: "cmunsx.ttf", postScriptNames: ["CMUSansSerif-Bold"]),
                OptionalFontFile(displayName: "CMU Sans Serif Bold Oblique", fileName: "cmunso.ttf", postScriptNames: ["CMUSansSerif-BoldOblique"]),
                OptionalFontFile(displayName: "CMU Sans Serif Demi Condensed", fileName: "cmunssdc.ttf", postScriptNames: ["CMUSansSerif-DemiCondensed"]),
                OptionalFontFile(displayName: "CMU Serif Roman", fileName: "cmunrm.ttf", postScriptNames: ["CMUSerif-Roman"]),
                OptionalFontFile(displayName: "CMU Serif Italic", fileName: "cmunti.ttf", postScriptNames: ["CMUSerif-Italic"]),
                OptionalFontFile(displayName: "CMU Serif Bold", fileName: "cmunbx.ttf", postScriptNames: ["CMUSerif-Bold"]),
                OptionalFontFile(displayName: "CMU Serif Bold Italic", fileName: "cmunbi.ttf", postScriptNames: ["CMUSerif-BoldItalic"]),
                OptionalFontFile(displayName: "CMU Serif Upright Italic", fileName: "cmunui.ttf", postScriptNames: ["CMUSerif-UprightItalic"]),
                OptionalFontFile(displayName: "CMU Serif Roman Slanted", fileName: "cmunsl.ttf", postScriptNames: ["CMUSerif-RomanSlanted"]),
                OptionalFontFile(displayName: "CMU Serif Bold Slanted", fileName: "cmunbl.ttf", postScriptNames: ["CMUSerif-BoldSlanted"]),
                OptionalFontFile(displayName: "CMU Classical Serif Italic", fileName: "cmunci.ttf", postScriptNames: ["CMUClassicalSerif-Italic"]),
                OptionalFontFile(displayName: "CMU Typewriter Light", fileName: "cmunbtl.ttf", postScriptNames: ["CMUTypewriter-Light"]),
                OptionalFontFile(displayName: "CMU Typewriter Light Oblique", fileName: "cmunbto.ttf", postScriptNames: ["CMUTypewriter-LightOblique"]),
                OptionalFontFile(displayName: "CMU Typewriter Regular", fileName: "cmuntt.ttf", postScriptNames: ["CMUTypewriter-Regular"]),
                OptionalFontFile(displayName: "CMU Typewriter Italic", fileName: "cmunit.ttf", postScriptNames: ["CMUTypewriter-Italic"]),
                OptionalFontFile(displayName: "CMU Typewriter Bold", fileName: "cmuntb.ttf", postScriptNames: ["CMUTypewriter-Bold"]),
                OptionalFontFile(displayName: "CMU Typewriter Bold Italic", fileName: "cmuntx.ttf", postScriptNames: ["CMUTypewriter-BoldItalic"]),
                OptionalFontFile(displayName: "CMU Typewriter Variable", fileName: "cmunvt.ttf", postScriptNames: ["CMUTypewriterVariable"]),
                OptionalFontFile(displayName: "CMU Typewriter Variable Italic", fileName: "cmunvi.ttf", postScriptNames: ["CMUTypewriterVariable-Italic"]),
                OptionalFontFile(displayName: "CMU Bright Roman", fileName: "cmunbmr.ttf", postScriptNames: ["CMUBright-Roman"]),
                OptionalFontFile(displayName: "CMU Bright Oblique", fileName: "cmunbmo.ttf", postScriptNames: ["CMUBright-Oblique"]),
                OptionalFontFile(displayName: "CMU Bright SemiBold", fileName: "cmunbsr.ttf", postScriptNames: ["CMUBright-SemiBold"]),
                OptionalFontFile(displayName: "CMU Bright SemiBold Oblique", fileName: "cmunbso.ttf", postScriptNames: ["CMUBright-SemiBoldOblique"]),
                OptionalFontFile(displayName: "CMU Concrete Roman", fileName: "cmunorm.ttf", postScriptNames: ["CMUConcrete-Roman"]),
                OptionalFontFile(displayName: "CMU Concrete Italic", fileName: "cmunoti.ttf", postScriptNames: ["CMUConcrete-Italic"]),
                OptionalFontFile(displayName: "CMU Concrete Bold", fileName: "cmunobx.ttf", postScriptNames: ["CMUConcrete-Bold"]),
                OptionalFontFile(displayName: "CMU Concrete Bold Italic", fileName: "cmunobi.ttf", postScriptNames: ["CMUConcrete-BoldItalic"]),
            ]
        ),
        OptionalFontPack(
            id: "lxgw-wenkai",
            styleID: "notebook",
            displayName: "霞鹜文楷",
            assetName: "MarkLeaf-fontpack-lxgw-wenkai.zip",
            sha256: "3b596205423d838ccd0965bfa2c7e8b6ebcb9d9284e1809e234ad1d5f441adef",
            licenseName: "SIL Open Font License 1.1",
            licenseURL: URL(string: "https://openfontlicense.org/open-font-license-official-text/")!,
            licenseFileName: "OFL.txt",
            files: [
                OptionalFontFile(displayName: "LXGW WenKai Light", fileName: "LXGWWenKai-Light.ttf", postScriptNames: ["LXGWWenKai-Light"]),
                OptionalFontFile(displayName: "LXGW WenKai Medium", fileName: "LXGWWenKai-Medium.ttf", postScriptNames: ["LXGWWenKai-Medium"]),
                OptionalFontFile(displayName: "LXGW WenKai Regular", fileName: "LXGWWenKai-Regular.ttf", postScriptNames: ["LXGWWenKai-Regular"]),
                OptionalFontFile(displayName: "LXGW WenKai Mono Light", fileName: "LXGWWenKaiMono-Light.ttf", postScriptNames: ["LXGWWenKaiMono-Light"]),
                OptionalFontFile(displayName: "LXGW WenKai Mono Medium", fileName: "LXGWWenKaiMono-Medium.ttf", postScriptNames: ["LXGWWenKaiMono-Medium"]),
                OptionalFontFile(displayName: "LXGW WenKai Mono Regular", fileName: "LXGWWenKaiMono-Regular.ttf", postScriptNames: ["LXGWWenKaiMono-Regular"]),
            ]
        ),
        // 这个包里没有随附许可证文件，字体内部也没有许可证字段。授权依据是作者（特里王）在活字库上的「字体授权」页：这几个字体列为免费商用，各字体的发布文章写明可以复制传播、嵌入软件应用，但不得单独或打包出售。站点是单页应用，授权页没有可直达的地址，许可证链接只能指到首页。
        // 文件名、PostScript 名称逐个核对于 1.7.2 的包。归档里的条目名是 GBK 编码且没有 UTF-8 标志，系统的 zip 读取器读不出这些名字，三端都靠自己的归档读取器按字节解码。
        OptionalFontPack(
            id: "old-typeface",
            styleID: "retro-print",
            displayName: "汇文/朝华字体",
            assetName: "MarkLeaf-fontpack-old-typeface.zip",
            sha256: "9ba9685369fd22f199fc45987f30cc5a44da5b41c4facd002e66ef10e9d997ad",
            licenseName: "活字库免费商用授权（huozi.cool）",
            licenseURL: URL(string: "https://huozi.cool/")!,
            licenseFileName: nil,
            files: [
                OptionalFontFile(displayName: "朝华标题 A", fileName: "朝華標題A.ttf", postScriptNames: ["ZhaohuaMinA-Bold"]),
                OptionalFontFile(displayName: "朝华打字机", fileName: "朝華打字機.ttf", postScriptNames: ["ZhaohuaTypeWriter-Light"]),
                OptionalFontFile(displayName: "汇文仿宋 V1.002", fileName: "汇文仿宋V1.002.TTF", postScriptNames: ["HuiwenFangsong-Regular"]),
                OptionalFontFile(displayName: "汇文港黑 V1.001", fileName: "汇文港黑V1.001.TTF", postScriptNames: ["HuiwenHKHei-Regular"]),
                OptionalFontFile(displayName: "汇文明朝体", fileName: "汇文明朝体.OTF", postScriptNames: ["Huiwen-mincho"]),
                OptionalFontFile(displayName: "汇文正楷 V1.001", fileName: "汇文正楷V1.001.TTF", postScriptNames: ["HuiwenZhengkai-Regular"]),
                OptionalFontFile(displayName: "京华老宋体 V3.0", fileName: "京華老宋体V3.0.TTF", postScriptNames: ["KingHwaOldSong"]),
            ]
        )
    ]
}
