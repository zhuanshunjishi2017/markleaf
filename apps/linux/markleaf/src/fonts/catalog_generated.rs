// 由 packages/optional-fonts/generate.mjs 生成，请勿手改（catalog_generated.rs）。
// 源文件是三端共用的 packages/optional-fonts/catalog.json；改完在仓库根目录运行
// `pnpm gen:optional-fonts` 重新生成，`pnpm check:optional-fonts` 只比对。

use crate::fonts::{Face, FontFile, License, Pack};

pub const RELEASE_TAG: &str = "1.7.2";

pub const PACKS: &[Pack] = &[
    Pack {
        id: "computer-modern",
        style_id: "latex",
        display_name: "Computer Modern",
        asset_name: "MarkLeaf-fontpack-computer-modern.zip",
        sha256: "0d98d62459a131271d3bcf8b0a3e7831b49f4487fdd1eeddfef471b97408dc0a",
        license: Some(License {
            name: "SIL Open Font License 1.1",
            url: "https://openfontlicense.org/open-font-license-official-text/",
            file_name: Some("SIL Open Font License.txt"),
        }),
        unavailable_reason: None,
        files: &[
            FontFile {
                name: "cmunss.ttf",
                postscript: "CMUSansSerif",
                face: None,
            },
            FontFile {
                name: "cmunsi.ttf",
                postscript: "CMUSansSerif-Oblique",
                face: None,
            },
            FontFile {
                name: "cmunsx.ttf",
                postscript: "CMUSansSerif-Bold",
                face: None,
            },
            FontFile {
                name: "cmunso.ttf",
                postscript: "CMUSansSerif-BoldOblique",
                face: None,
            },
            FontFile {
                name: "cmunssdc.ttf",
                postscript: "CMUSansSerif-DemiCondensed",
                face: None,
            },
            FontFile {
                name: "cmunrm.ttf",
                postscript: "CMUSerif-Roman",
                face: Some(Face {
                    families: &["CMU Serif", "Computer Modern", "Latin Modern Roman"],
                    weight: "normal",
                    style: "normal",
                }),
            },
            FontFile {
                name: "cmunti.ttf",
                postscript: "CMUSerif-Italic",
                face: Some(Face {
                    families: &["CMU Serif", "Computer Modern", "Latin Modern Roman"],
                    weight: "normal",
                    style: "italic",
                }),
            },
            FontFile {
                name: "cmunbx.ttf",
                postscript: "CMUSerif-Bold",
                face: Some(Face {
                    families: &["CMU Serif", "Computer Modern", "Latin Modern Roman"],
                    weight: "bold",
                    style: "normal",
                }),
            },
            FontFile {
                name: "cmunbi.ttf",
                postscript: "CMUSerif-BoldItalic",
                face: Some(Face {
                    families: &["CMU Serif", "Computer Modern", "Latin Modern Roman"],
                    weight: "bold",
                    style: "italic",
                }),
            },
            FontFile {
                name: "cmunui.ttf",
                postscript: "CMUSerif-UprightItalic",
                face: None,
            },
            FontFile {
                name: "cmunsl.ttf",
                postscript: "CMUSerif-RomanSlanted",
                face: None,
            },
            FontFile {
                name: "cmunbl.ttf",
                postscript: "CMUSerif-BoldSlanted",
                face: None,
            },
            FontFile {
                name: "cmunci.ttf",
                postscript: "CMUClassicalSerif-Italic",
                face: None,
            },
            FontFile {
                name: "cmunbtl.ttf",
                postscript: "CMUTypewriter-Light",
                face: Some(Face {
                    families: &["CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"],
                    weight: "300",
                    style: "normal",
                }),
            },
            FontFile {
                name: "cmunbto.ttf",
                postscript: "CMUTypewriter-LightOblique",
                face: Some(Face {
                    families: &["CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"],
                    weight: "300",
                    style: "italic",
                }),
            },
            FontFile {
                name: "cmuntt.ttf",
                postscript: "CMUTypewriter-Regular",
                face: Some(Face {
                    families: &["CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"],
                    weight: "normal",
                    style: "normal",
                }),
            },
            FontFile {
                name: "cmunit.ttf",
                postscript: "CMUTypewriter-Italic",
                face: Some(Face {
                    families: &["CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"],
                    weight: "normal",
                    style: "italic",
                }),
            },
            FontFile {
                name: "cmuntb.ttf",
                postscript: "CMUTypewriter-Bold",
                face: Some(Face {
                    families: &["CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"],
                    weight: "bold",
                    style: "normal",
                }),
            },
            FontFile {
                name: "cmuntx.ttf",
                postscript: "CMUTypewriter-BoldItalic",
                face: Some(Face {
                    families: &["CMU Typewriter Text", "Computer Modern Typewriter", "Latin Modern Mono"],
                    weight: "bold",
                    style: "italic",
                }),
            },
            FontFile {
                name: "cmunvt.ttf",
                postscript: "CMUTypewriterVariable",
                face: None,
            },
            FontFile {
                name: "cmunvi.ttf",
                postscript: "CMUTypewriterVariable-Italic",
                face: None,
            },
            FontFile {
                name: "cmunbmr.ttf",
                postscript: "CMUBright-Roman",
                face: None,
            },
            FontFile {
                name: "cmunbmo.ttf",
                postscript: "CMUBright-Oblique",
                face: None,
            },
            FontFile {
                name: "cmunbsr.ttf",
                postscript: "CMUBright-SemiBold",
                face: None,
            },
            FontFile {
                name: "cmunbso.ttf",
                postscript: "CMUBright-SemiBoldOblique",
                face: None,
            },
            FontFile {
                name: "cmunorm.ttf",
                postscript: "CMUConcrete-Roman",
                face: None,
            },
            FontFile {
                name: "cmunoti.ttf",
                postscript: "CMUConcrete-Italic",
                face: None,
            },
            FontFile {
                name: "cmunobx.ttf",
                postscript: "CMUConcrete-Bold",
                face: None,
            },
            FontFile {
                name: "cmunobi.ttf",
                postscript: "CMUConcrete-BoldItalic",
                face: None,
            },
        ],
    },
    Pack {
        id: "lxgw-wenkai",
        style_id: "notebook",
        display_name: "霞鹜文楷",
        asset_name: "MarkLeaf-fontpack-lxgw-wenkai.zip",
        sha256: "3b596205423d838ccd0965bfa2c7e8b6ebcb9d9284e1809e234ad1d5f441adef",
        license: Some(License {
            name: "SIL Open Font License 1.1",
            url: "https://openfontlicense.org/open-font-license-official-text/",
            file_name: Some("OFL.txt"),
        }),
        unavailable_reason: None,
        files: &[
            FontFile {
                name: "LXGWWenKai-Light.ttf",
                postscript: "LXGWWenKai-Light",
                face: Some(Face {
                    families: &["LXGW WenKai", "霞鹜文楷"],
                    weight: "300",
                    style: "normal",
                }),
            },
            FontFile {
                name: "LXGWWenKai-Medium.ttf",
                postscript: "LXGWWenKai-Medium",
                face: Some(Face {
                    families: &["LXGW WenKai", "霞鹜文楷"],
                    weight: "500",
                    style: "normal",
                }),
            },
            FontFile {
                name: "LXGWWenKai-Regular.ttf",
                postscript: "LXGWWenKai-Regular",
                face: Some(Face {
                    families: &["LXGW WenKai", "霞鹜文楷"],
                    weight: "normal",
                    style: "normal",
                }),
            },
            FontFile {
                name: "LXGWWenKaiMono-Light.ttf",
                postscript: "LXGWWenKaiMono-Light",
                face: Some(Face {
                    families: &["LXGW WenKai Mono"],
                    weight: "300",
                    style: "normal",
                }),
            },
            FontFile {
                name: "LXGWWenKaiMono-Medium.ttf",
                postscript: "LXGWWenKaiMono-Medium",
                face: Some(Face {
                    families: &["LXGW WenKai Mono"],
                    weight: "500",
                    style: "normal",
                }),
            },
            FontFile {
                name: "LXGWWenKaiMono-Regular.ttf",
                postscript: "LXGWWenKaiMono-Regular",
                face: Some(Face {
                    families: &["LXGW WenKai Mono"],
                    weight: "normal",
                    style: "normal",
                }),
            },
        ],
    },
    Pack {
        id: "old-typeface",
        style_id: "retro-print",
        display_name: "汇文/朝华字体",
        asset_name: "MarkLeaf-fontpack-old-typeface.zip",
        sha256: "9ba9685369fd22f199fc45987f30cc5a44da5b41c4facd002e66ef10e9d997ad",
        license: Some(License {
            name: "活字库免费商用授权（huozi.cool）",
            url: "https://huozi.cool/",
            file_name: None,
        }),
        unavailable_reason: None,
        files: &[
            FontFile {
                name: "朝華標題A.ttf",
                postscript: "ZhaohuaMinA-Bold",
                face: Some(Face {
                    families: &["ZhaohuaMinA", "朝华标题A"],
                    weight: "bold",
                    style: "normal",
                }),
            },
            FontFile {
                name: "朝華打字機.ttf",
                postscript: "ZhaohuaTypeWriter-Light",
                face: Some(Face {
                    families: &["ZhaohuaTypeWriter", "朝华打字机"],
                    weight: "300",
                    style: "normal",
                }),
            },
            FontFile {
                name: "汇文仿宋V1.002.TTF",
                postscript: "HuiwenFangsong-Regular",
                face: Some(Face {
                    families: &["Huiwen-Fangsong", "汇文仿宋"],
                    weight: "500",
                    style: "normal",
                }),
            },
            FontFile {
                name: "汇文港黑V1.001.TTF",
                postscript: "HuiwenHKHei-Regular",
                face: Some(Face {
                    families: &["Huiwen-HKHei", "汇文港黑"],
                    weight: "500",
                    style: "normal",
                }),
            },
            FontFile {
                name: "汇文明朝体.OTF",
                postscript: "Huiwen-mincho",
                face: Some(Face {
                    families: &["Huiwen-mincho"],
                    weight: "normal",
                    style: "normal",
                }),
            },
            FontFile {
                name: "汇文正楷V1.001.TTF",
                postscript: "HuiwenZhengkai-Regular",
                face: Some(Face {
                    families: &["Huiwen-ZhengKai", "汇文正楷"],
                    weight: "500",
                    style: "normal",
                }),
            },
            FontFile {
                name: "京華老宋体V3.0.TTF",
                postscript: "KingHwaOldSong",
                face: Some(Face {
                    families: &["KingHwaOldSong"],
                    weight: "normal",
                    style: "normal",
                }),
            },
        ],
    },
];
