// 内置文档的菜单顺序与 macOS 的 SampleDocumentResource 一致。
use std::path::{Path, PathBuf};

use super::session::SessionWindow;

pub(crate) struct Sample {
    pub command: &'static str,
    file: &'static str,
}

pub(crate) const SAMPLES: &[(&str, Sample)] = &[
    ("Markdown 基础", Sample { command: "openSampleMarkdownBasics", file: "markdown-basics.md" }),
    ("列表与任务", Sample { command: "openSampleListsAndTasks", file: "lists-and-tasks.md" }),
    ("表格", Sample { command: "openSampleTables", file: "tables.md" }),
    ("图片", Sample { command: "openSampleImages", file: "images.md" }),
    ("脚注与链接", Sample { command: "openSampleFootnotesAndLinks", file: "footnotes-and-links.md" }),
    ("提示框", Sample { command: "openSampleAlert", file: "alert-examples.md" }),
    ("代码块", Sample { command: "openSampleCodeBlocks", file: "code-blocks.md" }),
    ("公式", Sample { command: "openSampleMathFormulas", file: "math-formulas.md" }),
    ("图表", Sample { command: "openSampleMermaidDiagrams", file: "mermaid-diagrams.md" }),
    ("YAML 基础", Sample { command: "openSampleYamlBasic", file: "yaml-front-matter-basic.md" }),
    ("YAML 进阶", Sample { command: "openSampleYamlAdvanced", file: "yaml-front-matter-advanced.md" }),
    ("中文排版样张", Sample { command: "openSampleTypography", file: "TypographyProjectionDemo.md" }),
];

pub(crate) fn sample(command: &str) -> Option<&'static Sample> {
    SAMPLES.iter().map(|(_, sample)| sample).find(|sample| sample.command == command)
}

#[derive(Clone, Copy)]
pub(crate) enum HelpDocument {
    Welcome,
    Changelog,
    Sample(&'static Sample),
}

impl HelpDocument {
    pub fn relative_path(self, language: &str) -> PathBuf {
        // Filesystem names are fixed even if a setting contains an unknown language.
        let language = match language {
            "zh-Hans" => "zh-Hans",
            "zh-Hant" => "zh-Hant",
            "ja-JP" => "ja-JP",
            _ => "en-US",
        };
        match self {
            Self::Welcome => PathBuf::from(format!("welcome/welcome.{language}.md")),
            Self::Changelog => PathBuf::from(format!("changelog/changelog.{language}.md")),
            Self::Sample(sample) => PathBuf::from("samples").join(sample.file),
        }
    }

    pub fn error_key(self) -> &'static str {
        match self {
            Self::Welcome => "无法打开欢迎文档",
            Self::Changelog => "无法打开更新内容",
            Self::Sample(_) => "无法打开示例文档",
        }
    }

    pub fn read_only(self) -> bool {
        !matches!(self, Self::Sample(_))
    }
}

pub(crate) fn copies_root() -> PathBuf {
    crate::app::storage_dirs().1.join("help-documents")
}

pub(crate) fn versioned_copies_root() -> PathBuf {
    copies_root().join(env!("CARGO_PKG_VERSION"))
}

/// Close or quit without restoring a window that only showed the update notes.
/// A window with a workspace, a regular tab, or an edited copy is still kept.
pub(crate) fn changelog_only_window(window: &SessionWindow, changelog_root: &Path) -> bool {
    let in_changelog_root = |path: Option<&str>| {
        path.and_then(|path| Path::new(path).parent()) == Some(changelog_root)
    };
    window.workspace_path.is_none()
        && (!window.tabs.is_empty() || !window.closed_tabs.is_empty())
        && window.tabs.iter().all(|tab| {
            tab.read_only && !tab.dirty && in_changelog_root(tab.path.as_deref())
        })
        && window.closed_tabs.iter().all(|tab| {
            tab.read_only && in_changelog_root(tab.path.as_deref())
        })
}

// An older settings file without a marker is an upgrade. A fresh install
// records the current version without opening a changelog.
pub(crate) fn changelog_on_launch(
    current: &str,
    last_shown: Option<&str>,
    settings_existed: bool,
) -> bool {
    match last_shown {
        None => settings_existed,
        Some(last) => version_order(current, last).is_some_and(|order| order.is_gt()),
    }
}

pub(crate) fn version_order(current: &str, last: &str) -> Option<std::cmp::Ordering> {
    fn components(version: &str) -> Option<Vec<u32>> {
        let mut parts = version.split('.').map(str::parse).collect::<Result<Vec<_>, _>>().ok()?;
        while parts.last() == Some(&0) {
            parts.pop();
        }
        Some(parts)
    }
    Some(components(current)?.cmp(&components(last)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_changelog_only_opens_for_existing_settings_or_a_newer_version() {
        for (previous, existed, expected) in [
            (None, false, false),
            (None, true, true),
            (Some("1.7.9"), true, true),
            (Some("1.7.10"), true, false),
            (Some("1.7.10.0"), true, false),
            (Some("1.8.0"), true, false),
            (Some("unknown"), true, false),
        ] {
            assert_eq!(changelog_on_launch("1.7.10", previous, existed), expected, "{previous:?}");
        }
    }

    #[test]
    fn archives_user_documents_but_not_a_changelog_only_window() {
        use crate::data::session::{ClosedTab, SessionTab};
        let root = Path::new("/cache/help-documents/1.7.10/changelog");
        let path = root.join("changelog.zh-Hans.md").to_string_lossy().into_owned();
        let mut window = SessionWindow::default();
        assert!(!changelog_only_window(&window, root));
        window.tabs.push(SessionTab { read_only: true, ..SessionTab::from_path(&path) });
        assert!(changelog_only_window(&window, root));
        window.tabs[0].dirty = true;
        assert!(!changelog_only_window(&window, root));
        window.tabs[0].dirty = false;
        window.tabs.push(SessionTab::from_path("/docs/notes.md"));
        assert!(!changelog_only_window(&window, root));
        window.tabs.clear();
        window.closed_tabs.push(ClosedTab { path: Some(path), read_only: true, ..Default::default() });
        assert!(changelog_only_window(&window, root));
    }

    #[test]
    fn help_uses_fixed_locale_names_and_preserves_the_shared_sample_filename() {
        assert_eq!(HelpDocument::Welcome.relative_path("zh-Hant"), PathBuf::from("welcome/welcome.zh-Hant.md"));
        assert_eq!(HelpDocument::Changelog.relative_path("../unknown"), PathBuf::from("changelog/changelog.en-US.md"));
        let typography = sample("openSampleTypography").expect("typography sample");
        assert_eq!(HelpDocument::Sample(typography).relative_path("ja-JP"), PathBuf::from("samples/TypographyProjectionDemo.md"));
    }
}
