import Foundation

/// 内置示例文档的稳定标识、资源路径与菜单命令映射。
/// 文件名同时是 Windows 端 `OpenSample*` 命令和翻译键的依据。
enum SampleDocumentResource: String, CaseIterable {
    case alertExamples = "alert-examples"
    case yamlBasic = "yaml-front-matter-basic"
    case yamlAdvanced = "yaml-front-matter-advanced"
    case markdownBasics = "markdown-basics"
    case listsAndTasks = "lists-and-tasks"
    case tables = "tables"
    case codeBlocks = "code-blocks"
    case mathFormulas = "math-formulas"
    case mermaidDiagrams = "mermaid-diagrams"
    case footnotesAndLinks = "footnotes-and-links"
    case images = "images"
    case typographyDemo = "TypographyProjectionDemo"

    var fileName: String {
        "\(rawValue).md"
    }

    /// 菜单标题的翻译键；`L10n` 的三张表都按这个键翻译。
    var titleKey: String {
        switch self {
        case .alertExamples: return "示例：提示框"
        case .yamlBasic: return "示例：YAML 基础"
        case .yamlAdvanced: return "示例：YAML 进阶"
        case .markdownBasics: return "示例：Markdown 基础"
        case .listsAndTasks: return "示例：列表与任务"
        case .tables: return "示例：表格"
        case .codeBlocks: return "示例：代码块"
        case .mathFormulas: return "示例：公式"
        case .mermaidDiagrams: return "示例：图表"
        case .footnotesAndLinks: return "示例：脚注与链接"
        case .images: return "示例：图片"
        case .typographyDemo: return "示例：中文排版样张"
        }
    }

    var command: String {
        switch self {
        case .alertExamples: return "openSampleAlert"
        case .yamlBasic: return "openSampleYamlBasic"
        case .yamlAdvanced: return "openSampleYamlAdvanced"
        case .markdownBasics: return "openSampleMarkdownBasics"
        case .listsAndTasks: return "openSampleListsAndTasks"
        case .tables: return "openSampleTables"
        case .codeBlocks: return "openSampleCodeBlocks"
        case .mathFormulas: return "openSampleMathFormulas"
        case .mermaidDiagrams: return "openSampleMermaidDiagrams"
        case .footnotesAndLinks: return "openSampleFootnotesAndLinks"
        case .images: return "openSampleImages"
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
