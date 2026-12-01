// 样式目录(对齐 macOS StyleManager):base.css 为基础样式;colors-*.css 为配色主题;
// 其余 css 为排版样式,按 @depends 拓扑排序。多目录时后者覆盖前者同名文件。
// 宿主在编辑器 ready 时把整个目录经 applyStyles 下发给内核;导出对话框也从这里取
// 排版样式与配色方案的候选列表。
use std::path::Path;
use std::sync::OnceLock;

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
pub struct StyleDefinition {
    pub id: String,
    pub display_name: String,
    pub css: String,
    pub depends_on: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColorTheme {
    pub id: String,
    pub display_name: String,
    pub css: String,
    pub is_dark: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StyleCatalog {
    pub base_css: String,
    pub styles: Vec<StyleDefinition>,
    pub color_themes: Vec<ColorTheme>,
}

impl StyleCatalog {
    /// 从样式目录装配;读不到任何 css 时返回 None(调用方回退为空目录)。
    pub fn load(directories: &[impl AsRef<Path>]) -> Option<Self> {
        // 文件名 → css;后面的目录覆盖前面的同名文件。读不到的目录跳过。
        let mut css_by_file: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        for directory in directories {
            let Ok(entries) = std::fs::read_dir(directory.as_ref()) else { continue };
            let mut files: Vec<_> = entries.flatten().collect();
            files.sort_by_key(|entry| entry.file_name());
            for entry in files {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("css") {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else { continue };
                if let Ok(css) = std::fs::read_to_string(&path) {
                    css_by_file.insert(name.to_string(), css);
                }
            }
        }
        if css_by_file.is_empty() {
            return None;
        }

        let mut base = String::new();
        let mut themes = Vec::new();
        let mut raw_styles = Vec::new();
        for (file_name, css) in css_by_file {
            if file_name == "base.css" {
                base = css;
                continue;
            }
            let id = file_name.trim_end_matches(".css").to_string();
            let meta = parse_metadata(&css, &id);
            if id.starts_with("colors-") {
                themes.push(ColorTheme {
                    id,
                    display_name: meta.name,
                    css,
                    is_dark: meta.mode.as_deref() == Some("dark"),
                });
            } else {
                raw_styles.push(StyleDefinition { id, display_name: meta.name, css, depends_on: meta.depends_on });
            }
        }
        Some(Self { base_css: base, styles: topological_sort(raw_styles), color_themes: themes })
    }

    /// 按 id 查主题;允许省略 `colors-` 前缀(Linux v1 的设置默认值与旧 settings.json
    /// 里写的是 apple-blue / apple-dark 这类不带前缀的 id)。
    pub fn theme(&self, id: &str) -> Option<&ColorTheme> {
        self.color_themes
            .iter()
            .find(|theme| theme.id == id)
            .or_else(|| {
                let prefixed = format!("colors-{id}");
                self.color_themes.iter().find(|theme| theme.id == prefixed)
            })
    }

    /// 指定外观下应使用的主题 id(对齐 macOS defaultThemeID):首选 id 不在目录里时
    /// 回退到内置默认主题,再回退到该外观的第一个主题,最后回退到任意主题。
    pub fn default_theme_id(&self, dark: bool, preferred: &str) -> Option<String> {
        if let Some(theme) = self.theme(preferred) {
            return Some(theme.id.clone());
        }
        let built_in = if dark { "colors-dark" } else { "colors-default-light" };
        if self.theme(built_in).is_some() {
            return Some(built_in.to_string());
        }
        self.color_themes
            .iter()
            .find(|theme| theme.is_dark == dark)
            .or_else(|| self.color_themes.first())
            .map(|theme| theme.id.clone())
    }

    /// applyStyles 载荷(内核只读 baseCss / colorThemeCss / styles / activeStyle /
    /// frontendFormatMenu)。
    pub fn apply_styles_payload(&self, active_style: &str, theme_css: &str, frontend_format_menu: bool) -> Value {
        let active_style =
            if self.styles.iter().any(|style| style.id == active_style) { active_style } else { "serif" };
        let styles: Vec<Value> = self
            .styles
            .iter()
            .map(|style| {
                let mut item = json!({ "id": style.id, "displayName": style.display_name, "css": style.css });
                if let Some(depends_on) = &style.depends_on {
                    item["dependsOn"] = json!(depends_on);
                }
                item
            })
            .collect();
        json!({
            "baseCss": self.base_css,
            "colorThemeCss": theme_css,
            "styles": styles,
            "activeStyle": active_style,
            "frontendFormatMenu": frontend_format_menu,
        })
    }
}

/// 编辑器当前应使用的主题 id:跟随系统时按深浅取默认主题,否则取设置里的主题;
/// 首选主题不在目录里时按外观回退。
pub fn resolve_theme_id(
    catalog: &StyleCatalog,
    follow_system: bool,
    dark: bool,
    color_theme: &str,
    default_light: &str,
    default_dark: &str,
) -> Option<String> {
    let preferred = if follow_system {
        if dark { default_dark } else { default_light }
    } else {
        color_theme
    };
    catalog.default_theme_id(dark, preferred)
}

struct Metadata {
    name: String,
    depends_on: Option<String>,
    mode: Option<String>,
}

/// 只扫描首个 /* ... */ 注释块里的 @name / @depends / @mode。
fn parse_metadata(css: &str, fallback_id: &str) -> Metadata {
    let mut meta = Metadata { name: fallback_id.to_string(), depends_on: None, mode: None };
    let Some(open) = css.find("/*") else { return meta };
    let Some(close) = css[open + 2..].find("*/").map(|offset| open + 2 + offset) else { return meta };
    for line in css[open + 2..close].lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("@name:") {
            let value = value.trim();
            if !value.is_empty() {
                meta.name = value.to_string();
            }
        } else if let Some(value) = line.strip_prefix("@depends:") {
            let value = value.trim();
            if !value.is_empty() {
                meta.depends_on = Some(value.to_string());
            }
        } else if let Some(value) = line.strip_prefix("@mode:") {
            let value = value.trim();
            if !value.is_empty() {
                meta.mode = Some(value.to_string());
            }
        }
    }
    meta
}

/// 依赖拓扑排序:被依赖的样式先注入;互相依赖等无法排序的剩余项按原序追加。
fn topological_sort(styles: Vec<StyleDefinition>) -> Vec<StyleDefinition> {
    let mut sorted: Vec<StyleDefinition> = Vec::new();
    let mut added: Vec<String> = Vec::new();
    let mut remaining = styles;
    loop {
        let mut kept = Vec::new();
        let mut changed = false;
        for style in remaining {
            match &style.depends_on {
                None => {
                    added.push(style.id.clone());
                    sorted.push(style);
                    changed = true;
                }
                Some(depends_on) if added.contains(depends_on) => {
                    added.push(style.id.clone());
                    sorted.push(style);
                    changed = true;
                }
                Some(_) => kept.push(style),
            }
        }
        remaining = kept;
        if remaining.is_empty() || !changed {
            break;
        }
    }
    sorted.append(&mut remaining);
    sorted
}

static GLOBAL: OnceLock<StyleCatalog> = OnceLock::new();

/// 进程级样式目录:应用启动时装配一次(先装配者优先);未初始化(冒烟/诊断)时为空目录。
pub fn init(directories: &[impl AsRef<Path>]) -> &'static StyleCatalog {
    let _ = GLOBAL.set(StyleCatalog::load(directories).unwrap_or_else(empty));
    GLOBAL.get_or_init(empty)
}

pub fn global() -> &'static StyleCatalog {
    GLOBAL.get_or_init(empty)
}

fn empty() -> StyleCatalog {
    StyleCatalog { base_css: String::new(), styles: Vec::new(), color_themes: Vec::new() }
}
