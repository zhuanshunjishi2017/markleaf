// 样式目录装配与主题解析(对齐 macOS StyleManager / defaultThemeID)。
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use markleaf::data::settings::AppSettings;
use markleaf::export::styles::{ColorTheme, StyleCatalog, resolve_theme_id};

static SEQ: AtomicU32 = AtomicU32::new(0);

/// 每个测试独占的临时目录;测试结束不清理(系统会回收临时目录)。
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "markleaf-styles-{}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed),
        name
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write(dir: &Path, name: &str, css: &str) {
    std::fs::write(dir.join(name), css).expect("write css");
}

/// 样例目录:文件名顺序刻意与依赖顺序相反,验证拓扑排序。
fn fixture() -> PathBuf {
    let dir = temp_dir("fixture");
    write(&dir, "base.css", "/* base */ .markleaf-document { margin: 0; }");
    write(&dir, "colors-paper.css", "/* @type: color-theme\n   @name: 纸张\n   @mode: light */\n:root { --bg-primary: #fff; }");
    write(&dir, "colors-night.css", "/* @type: color-theme\n   @name: 夜间\n   @mode: dark */\n:root { --bg-primary: #000; }");
    write(&dir, "colors-plain.css", ":root { --bg-primary: #eee; }");
    write(&dir, "a-serif.css", "/* @type: typography\n   @name: 衬线\n   @depends: z-print */\n.markleaf-style-serif p {}");
    write(&dir, "b-latex.css", "/* @type: typography\n   @name: LaTeX\n   @depends: a-serif */\n.markleaf-style-latex p {}");
    write(&dir, "m-magazine.css", "/* @type: typography\n   @name: 杂志 */\n.markleaf-style-magazine p {}");
    write(&dir, "z-print.css", "/* @type: typography\n   @name: 印刷品 */\n.markleaf-style-print p {}");
    dir
}

#[test]
fn load_splits_base_themes_and_topologically_sorted_styles() {
    let catalog = StyleCatalog::load(&[fixture()]).expect("catalog");
    assert!(catalog.base_css.contains("/* base */"));
    let ids: Vec<&str> = catalog.styles.iter().map(|style| style.id.as_str()).collect();
    // 被依赖的样式先注入:m-magazine / z-print 无依赖,随后 a-serif,最后 b-latex。
    assert_eq!(ids, ["m-magazine", "z-print", "a-serif", "b-latex"]);
    let serif = catalog.styles.iter().find(|style| style.id == "a-serif").unwrap();
    assert_eq!(serif.display_name, "衬线");
    assert_eq!(serif.depends_on.as_deref(), Some("z-print"));
    let themes: Vec<&str> = catalog.color_themes.iter().map(|theme| theme.id.as_str()).collect();
    assert_eq!(themes, ["colors-night", "colors-paper", "colors-plain"]);
    assert_eq!(catalog.theme("colors-paper").unwrap().display_name, "纸张");
    assert!(catalog.theme("colors-night").unwrap().is_dark);
    assert!(!catalog.theme("colors-paper").unwrap().is_dark);
    // 没有 @mode 的主题按浅色;没有 @name 的显示名回退为 id。
    assert!(!catalog.theme("colors-plain").unwrap().is_dark);
    assert_eq!(catalog.theme("colors-plain").unwrap().display_name, "colors-plain");
}

#[test]
fn theme_lookup_accepts_ids_without_the_colors_prefix() {
    // Linux v1 的设置默认值是不带前缀的 apple-blue / apple-dark,旧 settings.json 里也有。
    let catalog = StyleCatalog::load(&[fixture()]).expect("catalog");
    assert_eq!(catalog.theme("paper").unwrap().id, "colors-paper");
    assert!(catalog.theme("night").unwrap().is_dark);
    assert!(catalog.theme("missing").is_none());
    assert_eq!(catalog.default_theme_id(true, "night").as_deref(), Some("colors-night"));
}

#[test]
fn later_directories_override_same_named_files() {
    let first = fixture();
    let second = temp_dir("override");
    write(&second, "colors-paper.css", "/* @type: color-theme\n   @name: 覆盖\n   @mode: dark */");
    write(&second, "readme.txt", "not a style");
    let catalog = StyleCatalog::load(&[first, second]).expect("catalog");
    assert_eq!(catalog.theme("colors-paper").unwrap().display_name, "覆盖");
    assert!(catalog.theme("colors-paper").unwrap().is_dark);
    assert_eq!(catalog.color_themes.len(), 3, "非 css 文件不参与");
}

#[test]
fn unreadable_directory_is_skipped_and_nothing_loadable_is_none() {
    let missing = temp_dir("nothing");
    std::fs::remove_dir(&missing).unwrap();
    let catalog = StyleCatalog::load(&[missing.clone(), fixture()]).expect("catalog");
    assert!(!catalog.base_css.is_empty());
    assert!(StyleCatalog::load(&[&missing]).is_none());
}

#[test]
fn cyclic_dependencies_keep_original_order_at_the_end() {
    let dir = temp_dir("cycle");
    write(&dir, "base.css", "");
    write(&dir, "a.css", "/* @depends: b */");
    write(&dir, "b.css", "/* @depends: a */");
    write(&dir, "c.css", "/* @depends: a */");
    let catalog = StyleCatalog::load(&[&dir]).expect("catalog");
    let ids: Vec<&str> = catalog.styles.iter().map(|style| style.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c"], "无法排序的项按原序追加");
}

#[test]
fn default_theme_id_prefers_known_then_builtin_then_any_of_that_appearance() {
    let catalog = StyleCatalog::load(&[fixture()]).expect("catalog");
    assert_eq!(catalog.default_theme_id(false, "colors-paper").as_deref(), Some("colors-paper"));
    // 目录里没有内置默认主题:回退到该外观的第一个主题(浅色取 colors-paper,深色取 colors-night)。
    assert_eq!(catalog.default_theme_id(true, "missing").as_deref(), Some("colors-night"));
    assert_eq!(catalog.default_theme_id(false, "missing").as_deref(), Some("colors-paper"));
    // 找不到同外观的主题时回退到任意主题。
    let dir = temp_dir("dark-only");
    write(&dir, "base.css", "");
    write(&dir, "colors-night.css", "/* @mode: dark */");
    let dark_only = StyleCatalog::load(&[&dir]).expect("catalog");
    assert_eq!(dark_only.default_theme_id(false, "missing").as_deref(), Some("colors-night"));
    assert!(StyleCatalog::load(&[temp_dir("empty")]).is_none());
}

#[test]
fn resolve_theme_id_follows_system_or_settings() {
    let catalog = StyleCatalog::load(&[fixture()]).expect("catalog");
    // 跟随系统:按深浅取默认主题,忽略设置里的主题。
    assert_eq!(
        resolve_theme_id(&catalog, true, true, "colors-paper", "colors-paper", "colors-night").as_deref(),
        Some("colors-night")
    );
    assert_eq!(
        resolve_theme_id(&catalog, true, false, "colors-night", "colors-paper", "colors-night").as_deref(),
        Some("colors-paper")
    );
    // 不跟随系统:用设置里的主题;该主题不在目录里时按外观回退。
    assert_eq!(
        resolve_theme_id(&catalog, false, true, "colors-paper", "colors-paper", "colors-night").as_deref(),
        Some("colors-paper")
    );
    assert_eq!(
        resolve_theme_id(&catalog, false, true, "colors-plain", "colors-paper", "colors-night").as_deref(),
        Some("colors-plain")
    );
    assert_eq!(
        resolve_theme_id(&catalog, false, true, "colors-gone", "colors-paper", "colors-night").as_deref(),
        Some("colors-night")
    );
}

#[test]
fn apply_styles_payload_carries_catalog_and_current_selection() {
    let catalog = StyleCatalog::load(&[fixture()]).expect("catalog");
    let payload = catalog.apply_styles_payload("a-serif", ":root{}", false);
    assert_eq!(payload["baseCss"], "/* base */ .markleaf-document { margin: 0; }");
    assert_eq!(payload["colorThemeCss"], ":root{}");
    assert_eq!(payload["activeStyle"], "a-serif");
    assert_eq!(payload["frontendFormatMenu"], false);
    let styles = payload["styles"].as_array().unwrap();
    let ids: Vec<&str> = styles.iter().map(|style| style["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["m-magazine", "z-print", "a-serif", "b-latex"]);
    assert_eq!(styles[0]["displayName"], "杂志");
    assert!(styles[0].get("dependsOn").is_none(), "无依赖不带 dependsOn");
    assert_eq!(styles[2]["dependsOn"], "z-print");
    // css 是整个文件内容(含元数据注释,与 macOS 下发的一致)。
    assert!(styles[2]["css"].as_str().unwrap().contains(".markleaf-style-serif p {}"));
    // 当前排版样式不在目录里时回退 serif;目录为空时仍是合法载荷。
    assert_eq!(catalog.apply_styles_payload("nope", "", true)["activeStyle"], "serif");
    let dir = temp_dir("only-base");
    write(&dir, "base.css", "b");
    let only_base = StyleCatalog::load(&[&dir]).unwrap();
    let payload = only_base.apply_styles_payload("serif", "", false);
    assert_eq!(payload["styles"], serde_json::json!([]));
    assert_eq!(payload["activeStyle"], "serif");
}

/// 真实样式目录(packages/styles,与各平台共用):Linux 默认设置引用的主题 id 必须存在,
/// 每个排版样式的依赖都能解析且排在前面。CI 与开发检出都带这个目录。
#[test]
fn real_catalog_satisfies_linux_defaults_and_dependencies() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packages/styles");
    let catalog = StyleCatalog::load(&[&root]).unwrap_or_else(|| panic!("样式目录缺失: {}", root.display()));
    assert!(!catalog.base_css.is_empty(), "base.css 不能为空");
    assert!(catalog.styles.len() >= 9, "排版样式数量异常: {}", catalog.styles.len());
    assert!(catalog.color_themes.len() >= 19, "配色主题数量异常: {}", catalog.color_themes.len());
    let settings = AppSettings::default();
    for id in [&settings.default_light_theme_id, &settings.default_dark_theme_id] {
        assert!(catalog.theme(id).is_some(), "Linux 默认主题 {id} 不在样式目录里");
    }
    assert!(catalog.styles.iter().any(|style| style.id == settings.markdown_style));
    for (index, style) in catalog.styles.iter().enumerate() {
        if let Some(depends_on) = &style.depends_on {
            let position = catalog.styles.iter().position(|other| &other.id == depends_on);
            assert!(position.is_some(), "{} 依赖的 {depends_on} 不存在", style.id);
            assert!(position.unwrap() < index, "{depends_on} 必须排在 {} 之前", style.id);
        }
    }
    let theme_ids: std::collections::HashSet<&str> = catalog.color_themes.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(theme_ids.len(), catalog.color_themes.len(), "主题 id 重复");
    let theme: ColorTheme = catalog.color_themes[0].clone();
    assert_eq!(theme, catalog.color_themes[0]);
}
