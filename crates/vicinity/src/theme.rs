//! The colors and the text sizes.
//!
//! The file `theme.json` contains the colors of the components. This module adds
//! the colors for the states of a connection.

use gpui_kit::{
    App, FontFeatures, Global, Hsla, Pixels, Rems, WindowAppearance,
    component::{ActiveTheme as _, Theme, ThemeConfig, ThemeMode, ThemeSet},
    px, rems, rgb,
};
use std::{rc::Rc, sync::Arc};
use vicinity_core::diagnosis::Health;

/// The text size of the sentence that describes the connection.
pub const HEADLINE: Rems = rems(1.5);
/// The text size of titles.
pub const TITLE: Rems = rems(1.0625);
/// The text size of lists and controls.
pub const BODY: Rems = rems(0.8125);
/// The text size of secondary information.
pub const CAPTION: Rems = rems(0.71875);

/// The height of the title bar. Its controls need more space than a title.
pub const TITLE_BAR_HEIGHT: Pixels = px(48.);

const THEMES: &str = include_str!("../assets/theme.json");
/// The yellow of the icon. Only dark text is readable on the color.
const SUN: u32 = 0xFF_D3_5C;
const INK: u32 = 0x33_27_07;

/// The themes of the light and the dark appearance.
struct Themes {
    light: Rc<ThemeConfig>,
    dark: Rc<ThemeConfig>,
}

impl Global for Themes {}

/// Installs the colors, and follows the appearance of macOS.
///
/// Call the function once, after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    let (light, dark) = load();
    cx.set_global(Themes {
        light: Rc::new(light),
        dark: Rc::new(dark),
    });
    apply(cx.window_appearance(), cx);
}

/// Changes the colors to an appearance.
pub fn apply(appearance: WindowAppearance, cx: &mut App) {
    let themes = cx.global::<Themes>();
    let (light, dark) = (themes.light.clone(), themes.dark.clone());
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    Theme::change(appearance, None, cx);
}

fn load() -> (ThemeConfig, ThemeConfig) {
    let set: ThemeSet = serde_json::from_str(THEMES).expect("the embedded themes are valid");
    let find = |mode| {
        set.themes
            .iter()
            .find(|theme| theme.mode == mode)
            .expect("the file contains both themes")
            .clone()
    };
    (find(ThemeMode::Light), find(ThemeMode::Dark))
}

/// Returns the text color for the state of a part of the connection.
pub fn health_color(health: Health, cx: &App) -> Hsla {
    let theme = cx.theme();
    match health {
        Health::Good => theme.green,
        Health::Impaired => theme.yellow,
        Health::Failed => theme.red,
        Health::NotApplicable | Health::Unknown => theme.muted_foreground,
    }
}

/// Returns the color of a large area that marks a state, and the color of an
/// icon on the area.
pub fn mark_colors(health: Health, cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme();
    match health {
        Health::Impaired => (rgb(SUN).into(), rgb(INK).into()),
        _ => (health_color(health, cx), theme.primary_foreground),
    }
}

/// Returns the features of a font whose digits all have the same width.
pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Rgba, TestAppContext};

    use super::*;

    /// The contrast that WCAG 2.2 requires for text.
    const TEXT: f32 = 4.5;

    fn luminance(color: Hsla) -> f32 {
        let Rgba { r, g, b, .. } = color.into();
        let linear = |value: f32| {
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.212_6 * linear(r) + 0.715_2 * linear(g) + 0.072_2 * linear(b)
    }

    fn contrast(first: Hsla, second: Hsla) -> f32 {
        let (first, second) = (luminance(first), luminance(second));
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    /// Returns the color that a person sees for a translucent color on a surface.
    fn composite(color: Hsla, surface: Hsla) -> Hsla {
        surface.blend(color)
    }

    #[gpui_kit::test]
    fn every_color_is_readable(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);
            for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
                apply(appearance, cx);
                let theme = cx.theme();
                let surfaces = [
                    theme.background,
                    theme.sidebar,
                    theme.list_hover,
                    composite(theme.list_active, theme.background),
                    theme.table_head,
                    theme.table_hover,
                    composite(theme.table_active, theme.background),
                ];
                let texts = [
                    theme.foreground,
                    theme.muted_foreground,
                    theme.link,
                    theme.red,
                    theme.green,
                    theme.yellow,
                    theme.magenta,
                    theme.primary,
                    theme.info,
                    theme.warning,
                    theme.danger,
                ];
                for surface in surfaces {
                    for text in texts {
                        let contrast = contrast(text, surface);
                        assert!(
                            contrast >= TEXT,
                            "{appearance:?}: {text} on {surface} has {contrast:.2}"
                        );
                    }
                }
                // An alert colors its surface with 4% of the color of its text.
                for text in [theme.info, theme.success, theme.warning, theme.danger] {
                    let surface = composite(text.opacity(0.04), theme.background);
                    assert!(contrast(text, surface) >= TEXT, "{appearance:?}: {text}");
                }
                assert!(contrast(theme.primary_foreground, theme.primary) >= TEXT);
                assert!(contrast(theme.danger_foreground, theme.danger) >= TEXT);
                for health in [Health::Good, Health::Impaired, Health::Failed] {
                    let (area, icon) = mark_colors(health, cx);
                    assert!(contrast(icon, area) >= TEXT, "{appearance:?}: {health:?}");
                }
            }
        });
    }
}
