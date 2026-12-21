// All windows share one settings store and one GTK display.
use crate::export::styles::{css_color, ColorTheme};
use adw::prelude::*;

fn palette(theme: &ColorTheme) -> String {
    let color = |key| {
        css_color(&theme.css, key).map(|(r, g, b)| {
            format!(
                "#{:02x}{:02x}{:02x}",
                (r * 255.).round() as u8,
                (g * 255.).round() as u8,
                (b * 255.).round() as u8
            )
        })
    };
    let (Some(page), Some(text)) = (color("--bg-primary"), color("--text-primary")) else {
        return String::new();
    };
    let shell = color("--bg-secondary").unwrap_or_else(|| page.clone());
    let mut css = String::new();
    let mut vars = String::new();
    // libadwaita 1.5 uses named colors, 1.6+ uses CSS custom properties.
    let mut define = |name: &str, value: &str| {
        css.push_str(&format!("@define-color {name} {value};\n"));
        vars.push_str(&format!("--{}: {value};\n", name.replace('_', "-")));
    };
    for part in [
        "window",
        "headerbar",
        "sidebar",
        "secondary_sidebar",
        "popover",
        "dialog",
    ] {
        define(&format!("{part}_bg_color"), &shell);
        define(&format!("{part}_fg_color"), &text);
    }
    define("headerbar_backdrop_color", &shell);
    for part in ["view", "card"] {
        define(&format!("{part}_bg_color"), &page);
        define(&format!("{part}_fg_color"), &text);
    }
    if let Some(accent) = color("--theme-light") {
        define("accent_bg_color", &accent);
        if let Some(fg) = color("--text-selected") {
            define("accent_fg_color", &fg);
        }
    }
    if gtk::minor_version() >= 16 && adw::minor_version() >= 6 {
        css.push_str(&format!(":root {{ {vars} }}"));
    }
    css
}

pub(super) fn apply(theme: Option<&ColorTheme>) {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    // Override only this display. The default manager still reports the system appearance.
    let manager = adw::StyleManager::for_display(&display);
    manager.set_color_scheme(match theme {
        Some(t) if t.is_dark => adw::ColorScheme::ForceDark,
        Some(_) => adw::ColorScheme::ForceLight,
        None => adw::ColorScheme::Default,
    });
    thread_local! {
        static PROVIDER: (gtk::CssProvider, std::cell::RefCell<String>) = {
            let provider = gtk::CssProvider::new();
            gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(),
                &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            (provider, Default::default())
        };
    }
    let css = theme.map(palette).unwrap_or_default();
    PROVIDER.with(|(provider, previous)| {
        if *previous.borrow() != css {
            provider.load_from_data(&css);
            previous.replace(css);
        }
    });
}
