// 把 AppSettings 变成内核认识的设置载荷(对齐 macOS EditorSession.applyPreferences)。
// 这里只做决定与序列化,不碰 GTK;窗口在 stylesApplied 之后、改设置之后调用。
use crate::data::settings::AppSettings;

/// 下发给内核的视觉变量。Linux 用 WebKit 原生 zoom level 缩放整个页面,
/// 所以这里始终发未缩放的基础值,visualScale 固定为 1.0(不能像 macOS 那样再乘一次)。
pub fn visual_variables(settings: &AppSettings) -> serde_json::Value {
    serde_json::json!({
        "lineHeight": format!("{:.2}", settings.visual_line_height),
        "visualScale": 1.0,
        "fontSize": format!("{:.2}px", f64::from(settings.visual_font_size)),
        "maxWidth": format!("{:.2}px", f64::from(settings.visual_max_content_width)),
        "sourceFontSize": format!("{:.2}px", f64::from(settings.source_font_size)),
        "sourceFontFamily": source_font_family(settings),
        "cjkLanguage": settings.cjk_language_tag,
        "visualCjkAutoSpacing": settings.visual_cjk_auto_spacing,
        "allowTableColumnResize": settings.allow_table_column_resize,
        "visualAdaptiveJustification": settings.visual_adaptive_justification,
        "ignoreMaxWidth": settings.visual_ignore_max_width,
        "usePointerAnchor": false,
        "anchorX": null,
        "anchorY": null,
    })
}

/// 源码字体:西文 + 中文(空 = 系统默认)+ monospace,与桌面端组装一致。
fn source_font_family(settings: &AppSettings) -> String {
    let western = quote_font(&settings.source_font_family);
    let cjk = if settings.source_cjk_font_family.trim().is_empty() {
        String::new()
    } else {
        quote_font(&settings.source_cjk_font_family)
    };
    match cjk.is_empty() {
        true => format!("{western}, monospace"),
        false => format!("{western}, {cjk}, monospace"),
    }
}

fn quote_font(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "\"monospace\"".to_string();
    }
    format!("\"{}\"", trimmed.replace('\\', "\\\\").replace('"', "\\\""))
}

/// setMarkdownEditingSettings 的 JSON 文本。字段名与共享内核的 MarkdownEditingSettings 一致。
pub fn markdown_editing_settings(settings: &AppSettings) -> String {
    serde_json::json!({
        "exitBlockOnEmptyEnter": settings.exit_block_on_empty_enter,
        "useShiftEnterHardBreak": settings.use_shift_enter_hard_break,
        "codeFence": settings.markdown_code_fence,
        "emphasisMarker": settings.markdown_emphasis_marker,
        "bulletMarker": settings.markdown_bullet_marker,
        "escapeLiteralSymbols": settings.escape_literal_symbols,
        "escapeMarkdownLiteralSymbols": settings.escape_markdown_literal_symbols,
        "codeBlockSpellcheck": settings.code_block_spellcheck,
    })
    .to_string()
}

/// 其余设置走内核命令。`lang` 是已经解析好的界面语言(zh-Hans/zh-Hant/en-US/ja-JP),
/// 内核自己会把 en-US/ja-JP 归一成 en/ja。
pub fn editor_commands(settings: &AppSettings, lang: &str) -> Vec<(&'static str, String)> {
    vec![
        ("setSourceIndent", settings.source_indent_width.to_string()),
        ("setCodeHighlightVisible", bool_text(settings.show_code_highlight)),
        ("setAutoHideScrollbar", bool_text(settings.auto_hide_scrollbars)),
        ("setBlockHandleVisible", bool_text(settings.show_paragraph_block_handle)),
        ("setLanguage", lang.to_string()),
        ("setMarkdownEditingSettings", markdown_editing_settings(settings)),
    ]
}

fn bool_text(value: bool) -> String {
    if value { "1".into() } else { "0".into() }
}

/// 页面里的视觉变量入口(协议之外,与 macOS 的 evaluateJavaScript 相同)。
pub fn apply_visual_variables_script(payload: &serde_json::Value) -> String {
    format!("window.__markleafApplyVisualVariables && window.__markleafApplyVisualVariables({payload});")
}

/// Linux 宿主的样式覆盖:共享 base.css 在 .cm-scroller 上写死了字体,覆盖了
/// --ml-source-font-family。只在 Linux 的 applyStyles 载荷末尾追加,不改共享内核。
pub const SOURCE_FONT_OVERRIDE_CSS: &str = r#"
/* Linux 宿主:让源码字体设置优先于 base.css 的默认字体。 */
#source-editor .cm-scroller {
  font-family: var(--ml-source-font-family, ui-monospace, monospace);
}
"#;

/// 把 Linux 专属的样式规则追加到 applyStyles 的 baseCss 末尾。
pub fn apply_host_style_overrides(payload: &mut serde_json::Value) {
    if let Some(serde_json::Value::String(css)) = payload.get_mut("baseCss") {
        css.push_str(SOURCE_FONT_OVERRIDE_CSS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_visual_variables_match_the_desktop_payload() {
        let settings = AppSettings::default();
        let payload = visual_variables(&settings);
        assert_eq!(payload["lineHeight"], "1.75");
        assert_eq!(payload["visualScale"], 1.0);
        assert_eq!(payload["fontSize"], "16.00px");
        assert_eq!(payload["maxWidth"], "820.00px");
        assert_eq!(payload["sourceFontSize"], "14.00px");
        assert_eq!(payload["sourceFontFamily"], "\"monospace\", monospace");
        assert_eq!(payload["cjkLanguage"], "zh-Hans");
        assert_eq!(payload["visualCjkAutoSpacing"], true);
        assert_eq!(payload["allowTableColumnResize"], true);
        assert_eq!(payload["visualAdaptiveJustification"], false);
        assert_eq!(payload["ignoreMaxWidth"], false);
        assert_eq!(payload["usePointerAnchor"], false);
    }

    #[test]
    fn webkit_zoom_does_not_change_the_base_typography() {
        let mut settings = AppSettings {
            visual_font_size: 19,
            visual_max_content_width: 900,
            source_font_size: 17,
            zoom_percent: 100,
            ..AppSettings::default()
        };
        let base = visual_variables(&settings);
        settings.zoom_percent = 250;
        let zoomed = visual_variables(&settings);
        // WebKit 自己放大页面;宿主不能再把字号与宽度乘一次。
        for key in ["fontSize", "maxWidth", "sourceFontSize", "lineHeight", "visualScale"] {
            assert_eq!(base[key], zoomed[key], "{key}");
        }
    }

    #[test]
    fn source_fonts_are_quoted_and_empty_cjk_uses_the_system_default() {
        let mut settings = AppSettings {
            source_font_family: "Test Mono".into(),
            source_cjk_font_family: String::new(),
            ..AppSettings::default()
        };
        assert_eq!(source_font_family(&settings), "\"Test Mono\", monospace");
        settings.source_cjk_font_family = "Noto Sans CJK".into();
        assert_eq!(source_font_family(&settings), "\"Test Mono\", \"Noto Sans CJK\", monospace");
        settings.source_cjk_font_family = String::new();
        settings.source_font_family = "A\"B\\C".into();
        assert_eq!(source_font_family(&settings), "\"A\\\"B\\\\C\", monospace");
    }

    #[test]
    fn markdown_payload_has_the_eight_kernel_fields() {
        let settings = AppSettings {
            exit_block_on_empty_enter: true,
            use_shift_enter_hard_break: false,
            markdown_code_fence: "tilde".into(),
            markdown_emphasis_marker: "underscore".into(),
            markdown_bullet_marker: "plus".into(),
            escape_literal_symbols: true,
            escape_markdown_literal_symbols: true,
            code_block_spellcheck: true,
            ..AppSettings::default()
        };
        let value: serde_json::Value = serde_json::from_str(&markdown_editing_settings(&settings)).expect("合法 JSON");
        assert_eq!(value, serde_json::json!({
            "exitBlockOnEmptyEnter": true,
            "useShiftEnterHardBreak": false,
            "codeFence": "tilde",
            "emphasisMarker": "underscore",
            "bulletMarker": "plus",
            "escapeLiteralSymbols": true,
            "escapeMarkdownLiteralSymbols": true,
            "codeBlockSpellcheck": true,
        }));
    }

    #[test]
    fn commands_cover_every_editor_preference_and_use_kernel_names() {
        let settings = AppSettings::default();
        let commands = editor_commands(&settings, "en-US");
        let names: Vec<&str> = commands.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, [
            "setSourceIndent",
            "setCodeHighlightVisible",
            "setAutoHideScrollbar",
            "setBlockHandleVisible",
            "setLanguage",
            "setMarkdownEditingSettings",
        ]);
        assert_eq!(commands[0].1, "2");
        assert_eq!(commands[1].1, "1");
        assert_eq!(commands[2].1, "1");
        assert_eq!(commands[3].1, "1");
        assert_eq!(commands[4].1, "en-US");
    }

    #[test]
    fn host_style_override_is_appended_without_changing_other_payload_fields() {
        let mut payload = serde_json::json!({ "baseCss": "body { color: red; }", "activeStyle": "serif" });
        apply_host_style_overrides(&mut payload);
        let css = payload["baseCss"].as_str().expect("baseCss 是字符串");
        assert!(css.starts_with("body { color: red; }"));
        assert!(css.ends_with(SOURCE_FONT_OVERRIDE_CSS));
        assert!(css.contains("--ml-source-font-family"));
        assert_eq!(payload["activeStyle"], "serif");

        // 没有 baseCss 的载荷原样不动。
        let mut without_base = serde_json::json!({ "activeStyle": "serif" });
        let before = without_base.clone();
        apply_host_style_overrides(&mut without_base);
        assert_eq!(without_base, before);
    }

    #[test]
    fn visual_script_calls_the_page_entry_point() {
        let payload = visual_variables(&AppSettings::default());
        let script = apply_visual_variables_script(&payload);
        assert!(script.starts_with("window.__markleafApplyVisualVariables && window.__markleafApplyVisualVariables("));
        assert!(script.ends_with(");"));
        assert!(script.contains("\"fontSize\":\"16.00px\""));
    }
}
