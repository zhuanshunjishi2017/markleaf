import Foundation

/// 内置示例文档的稳定标识、资源路径与菜单命令映射。
/// 文件名同时是 Windows 端 `OpenSample*` 命令和翻译键的依据。
///
/// `allCases` 的顺序就是「帮助 › 示例文档」菜单的顺序，由浅入深：
/// 先是日常写作，再是专用内容块，最后是文档级的元数据与排版。
/// Windows 端的 `BuildHelpMenu` 必须保持同一顺序，由菜单架构契约测试守着。
enum SampleDocumentResource: String, CaseIterable {
    case markdownBasics = "markdown-basics"
    case listsAndTasks = "lists-and-tasks"
    case tables = "tables"
    case images = "images"
    case footnotesAndLinks = "footnotes-and-links"
    case alertExamples = "alert-examples"
    case codeBlocks = "code-blocks"
    case mathFormulas = "math-formulas"
    case mermaidDiagrams = "mermaid-diagrams"
    case yamlBasic = "yaml-front-matter-basic"
    case yamlAdvanced = "yaml-front-matter-advanced"
    case typographyDemo = "TypographyProjectionDemo"

    var fileName: String {
        "\(rawValue).md"
    }

    /// 菜单标题的翻译键；`L10n` 的三张表都按这个键翻译。
    /// 上一级子菜单已经叫「示例文档」，标题只写主题本身，不带「示例」前缀。
    /// 表格、图片、提示框、代码块、图表与「插入」菜单的同名项共用一个键和译文。
    var titleKey: String {
        switch self {
        case .markdownBasics: return "Markdown 基础"
        case .listsAndTasks: return "列表与任务"
        case .tables: return "表格"
        case .images: return "图片"
        case .footnotesAndLinks: return "脚注与链接"
        case .alertExamples: return "提示框"
        case .codeBlocks: return "代码块"
        case .mathFormulas: return "公式"
        case .mermaidDiagrams: return "图表"
        case .yamlBasic: return "YAML 基础"
        case .yamlAdvanced: return "YAML 进阶"
        case .typographyDemo: return "中文排版样张"
        }
    }

    /// 各分支与 `allCases` 同序；菜单架构契约测试按这里的顺序对照 Windows。
    var command: String {
        switch self {
        case .markdownBasics: return "openSampleMarkdownBasics"
        case .listsAndTasks: return "openSampleListsAndTasks"
        case .tables: return "openSampleTables"
        case .images: return "openSampleImages"
        case .footnotesAndLinks: return "openSampleFootnotesAndLinks"
        case .alertExamples: return "openSampleAlert"
        case .codeBlocks: return "openSampleCodeBlocks"
        case .mathFormulas: return "openSampleMathFormulas"
        case .mermaidDiagrams: return "openSampleMermaidDiagrams"
        case .yamlBasic: return "openSampleYamlBasic"
        case .yamlAdvanced: return "openSampleYamlAdvanced"
        case .typographyDemo: return "openSampleTypography"
        }
    }

    init?(command: String) {
        guard let sample = SampleDocumentResource.allCases.first(where: { $0.command == command }) else {
            return nil
        }
        self = sample
    }

    func bundledURL(in bundle: Bundle) -> URL? {
        bundle.url(
            forResource: rawValue,
            withExtension: "md",
            subdirectory: "Samples"
        )
    }

    func cachedURL(cacheDirectory: URL) -> URL {
        cacheDirectory.appendingPathComponent(fileName)
    }
}
