// 样式目录(对齐 macOS StyleManager):base.css 为基础样式;colors-*.css 为配色主题;
// 其余 css 为排版样式,按 @depends 拓扑排序。多目录时后者覆盖前者同名文件。
// 宿主在编辑器 ready 时把整个目录经 applyStyles 下发给内核;导出对话框也从这里取
// 排版样式与配色方案的候选列表。
use std::path::Path;
use std::sync::{OnceLock, RwLock, RwLockReadGuard};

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

static GLOBAL: OnceLock<RwLock<StyleCatalog>> = OnceLock::new();

/// 进程级样式目录:应用启动时装配;用户导入主题后可以重新装配。
pub fn init(directories: &[impl AsRef<Path>]) {
    let catalog = StyleCatalog::load(directories).unwrap_or_else(empty);
    let cell = GLOBAL.get_or_init(|| RwLock::new(empty()));
    *cell.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = catalog;
}

/// 重新装配样式目录(导入主题之后):目录顺序与 [`init`] 相同,后者覆盖前者同名文件。
pub fn reload(directories: &[impl AsRef<Path>]) {
    init(directories);
}

pub fn global() -> RwLockReadGuard<'static, StyleCatalog> {
    GLOBAL.get_or_init(|| RwLock::new(empty())).read().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn empty() -> StyleCatalog {
    StyleCatalog { base_css: String::new(), styles: Vec::new(), color_themes: Vec::new() }
}

/// 主题文件的文件名要求(对齐 macOS StyleManager.isThemeFileName):
/// `colors-<名字>.css`,名字不能为空,也不能带路径分隔符。
pub fn is_theme_file_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("colors-") else { return false };
    let Some(stem) = rest.strip_suffix(".css") else { return false };
    !stem.is_empty() && !stem.contains('/') && !stem.contains('\\')
}

/// 主题文件的内容要求(对齐 macOS StyleManager.isValidThemeContent):
/// 有 `@type: color-theme` 标记,或至少一行可解析的颜色变量。
pub fn has_theme_content(css: &str) -> bool {
    css.contains("@type: color-theme")
        || css.lines().any(|line| {
            let line = line.trim();
            line.starts_with("--") && line.contains(':')
        })
}

/// 从主题 CSS 里取一个颜色变量(`#RGB` / `#RRGGBB`),用于主题列表的色块。
pub fn css_color(css: &str, variable: &str) -> Option<(f64, f64, f64)> {
    let prefix = format!("{variable}:");
    for line in css.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix(&prefix) else { continue };
        let value = rest.trim().trim_end_matches(';').trim();
        return parse_hex_color(value);
    }
    None
}

fn parse_hex_color(value: &str) -> Option<(f64, f64, f64)> {
    let hex = value.strip_prefix('#')?;
    let pairs: Vec<u8> = match hex.len() {
        3 => hex
            .chars()
            .map(|c| {
                let digit = c.to_digit(16)? as u8;
                Some(digit * 16 + digit)
            })
            .collect::<Option<Vec<_>>>()?,
        6 => (0..3)
            .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok())
            .collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    Some((f64::from(pairs[0]) / 255.0, f64::from(pairs[1]) / 255.0, f64::from(pairs[2]) / 255.0))
}

/// 需要可选字体包的排版样式:镜像 `packages/optional-fonts/catalog.json` 的
/// styleId 与字体家族(字体包的安装器在 M4 接入;这里先用来标「缺字体」)。
pub const OPTIONAL_STYLE_FONTS: &[(&str, &[&str])] = &[
    (
        "latex",
        &["Latin Modern Roman", "Computer Modern", "CMU Serif", "Latin Modern Mono", "CMU Typewriter Text", "Computer Modern Typewriter"],
    ),
    ("notebook", &["LXGW WenKai", "LXGW WenKai Mono"]),
    (
        "retro-print",
        &["Huiwen-Fangsong", "Huiwen-HKHei", "Huiwen-ZhengKai", "Huiwen-mincho", "KingHwaOldSong", "ZhaohuaMinA"],
    ),
];

/// 该排版样式依赖、但一个字体家族都没装的可选字体包:返回各包缺的字体家族。
/// `installed` 按字体家族名判断是否可用。
pub fn missing_optional_fonts(style_id: &str, installed: &dyn Fn(&str) -> bool) -> Vec<&'static [&'static str]> {
    OPTIONAL_STYLE_FONTS
        .iter()
        .filter(|(id, families)| *id == style_id && !families.iter().any(|family| installed(family)))
        .map(|(_, families)| *families)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_file_names_follow_the_colors_prefix_rule() {
        assert!(is_theme_file_name("colors-solarized.css"));
        assert!(!is_theme_file_name("solarized.css"));
        assert!(!is_theme_file_name("colors-.css"));
        assert!(!is_theme_file_name("colors-a/b.css"));
        assert!(!is_theme_file_name("colors-a\\b.css"));
    }

    #[test]
    fn theme_content_needs_a_marker_or_a_color_variable() {
        assert!(has_theme_content("/* @type: color-theme */"));
        assert!(has_theme_content(":root {\n  --bg-primary: #fff;\n}"));
        assert!(!has_theme_content("body { color: red; }"));
    }

    #[test]
    fn colors_are_read_from_css_variables() {
        let css = ":root {\n  --bg-primary: #102030;\n  --theme-light: #abc;\n}";
        let (r, g, b) = css_color(css, "--bg-primary").expect("bg");
        assert!((r - 16.0 / 255.0).abs() < 1e-9);
        assert!((g - 32.0 / 255.0).abs() < 1e-9);
        assert!((b - 48.0 / 255.0).abs() < 1e-9);
        let (r, g, b) = css_color(css, "--theme-light").expect("accent");
        assert!((r - 170.0 / 255.0).abs() < 1e-9);
        assert!((g - 187.0 / 255.0).abs() < 1e-9);
        assert!((b - 204.0 / 255.0).abs() < 1e-9);
        assert_eq!(css_color(css, "--missing"), None);
        assert_eq!(css_color("--x: not-a-color;", "--x"), None);
    }

    #[test]
    fn optional_font_packs_are_missing_only_when_no_family_is_installed() {
        // 一个家族装了就够:样式的回退链能用上它。
        let installed_all = |family: &str| family == "CMU Serif";
        assert!(missing_optional_fonts("latex", &installed_all).is_empty());
        let installed_none = |_: &str| false;
        let missing = missing_optional_fonts("latex", &installed_none);
        assert_eq!(missing.len(), 1);
        assert!(missing[0].contains(&"Latin Modern Roman"));
        // 没有可选字体依赖的样式不受影响。
        assert!(missing_optional_fonts("serif", &installed_none).is_empty());
        assert!(missing_optional_fonts("notebook", &|family: &str| family == "LXGW WenKai").is_empty());
    }
}
