//! Product color tokens for the desktop client.
//!
//! These are deliberately plain data types: no GPUI types leak in here, so the
//! palettes can be asserted in headless tests and projected into GPUI Kit's
//! semantic theme by [`crate::ui::theme_bridge`].
//!
//! [`ThemeId::System`] resolves against the OS preference; detecting that
//! preference belongs to the platform layer.

use std::fmt;

/// Straight sRGB color with 8-bit channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    fn linear_channel(channel: u8) -> f64 {
        let srgb = f64::from(channel) / 255.0;
        if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    }

    /// WCAG relative luminance of the RGB channels; alpha is ignored.
    pub fn relative_luminance(self) -> f64 {
        0.2126 * Self::linear_channel(self.r)
            + 0.7152 * Self::linear_channel(self.g)
            + 0.0722 * Self::linear_channel(self.b)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "#{:02x}{:02x}{:02x}{:02x}",
            self.r, self.g, self.b, self.a
        )
    }
}

/// Persisted theme preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeId {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeId {
    /// Parse a persisted theme name; unknown values fall back to `System`.
    pub fn from_text(text: &str) -> Self {
        match text {
            "dark" => ThemeId::Dark,
            "light" => ThemeId::Light,
            _ => ThemeId::System,
        }
    }

    /// Port of `theme_to_text()`.
    pub fn as_text(self) -> &'static str {
        match self {
            ThemeId::Dark => "dark",
            ThemeId::Light => "light",
            ThemeId::System => "system",
        }
    }

    /// Resolve `System` against a desktop preference. The platform layer owns
    /// detecting that preference; callers pass the result in.
    pub fn resolved(self, system_is_dark: bool) -> Self {
        match self {
            ThemeId::System if system_is_dark => ThemeId::Dark,
            ThemeId::System => ThemeId::Light,
            other => other,
        }
    }
}

impl fmt::Display for ThemeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_text())
    }
}

/// Product palette. All fields are owned by this module and projected into
/// GPUI Kit roles by the theme bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePalette {
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_dim: Color,
    pub green: Color,
    pub red: Color,
    pub amber: Color,
    pub white: Color,
    pub disabled: Color,
    pub accent_hover: Color,
    pub status_blue: Color,
    pub status_purple: Color,
    pub status_orange: Color,
    pub status_green: Color,
    pub status_gold: Color,
    pub status_done: Color,
    pub status_error: Color,
    pub status_cyan: Color,
    /// Low-glare surfaces paired with the status/file-category foregrounds.
    /// Raw colors live here, never in the widgets that consume the tones.
    pub status_blue_soft: Color,
    pub status_purple_soft: Color,
    pub status_gold_soft: Color,
    pub status_done_soft: Color,
    pub status_cyan_soft: Color,
    /// Navigation sidebar surface; distinct from the main canvas.
    pub sidebar_bg: Color,
    /// Selected navigation row inside the sidebar.
    pub sidebar_active: Color,
    /// Selected download row fill and its hairline boundary.
    pub row_selected: Color,
    pub row_selected_border: Color,
    /// Count pills in the sidebar.
    pub badge_red: Color,
    /// Soft destructive action surface, used by the Delete file toolbar action.
    pub danger_soft: Color,
    pub danger_soft_text: Color,
    pub modal_clear: Color,
    pub modal_shade: Color,
}

/// Low-glare dark palette. Foregrounds remain readable without approaching
/// pure white, and each soft status surface stays close to the canvas.
pub const DARK: ThemePalette = ThemePalette {
    bg: Color::rgb(19, 23, 28),
    surface: Color::rgb(24, 29, 35),
    surface2: Color::rgb(32, 39, 47),
    border: Color::rgb(54, 64, 74),
    text: Color::rgb(225, 230, 234),
    muted: Color::rgb(148, 159, 170),
    accent: Color::rgb(115, 157, 179),
    accent_dim: Color::rgb(38, 54, 65),
    green: Color::rgb(119, 169, 141),
    red: Color::rgb(184, 99, 105),
    amber: Color::rgb(190, 164, 116),
    white: Color::rgb(238, 240, 242),
    disabled: Color::rgb(103, 116, 129),
    accent_hover: Color::rgb(137, 177, 197),
    status_blue: Color::rgb(133, 172, 195),
    status_purple: Color::rgb(165, 148, 184),
    status_orange: Color::rgb(190, 137, 107),
    status_green: Color::rgb(130, 180, 151),
    status_gold: Color::rgb(202, 176, 127),
    status_done: Color::rgb(119, 169, 141),
    status_error: Color::rgb(205, 137, 140),
    status_cyan: Color::rgb(112, 165, 169),
    status_blue_soft: Color::rgb(29, 44, 55),
    status_purple_soft: Color::rgb(42, 36, 50),
    status_gold_soft: Color::rgb(47, 42, 32),
    status_done_soft: Color::rgb(28, 45, 38),
    status_cyan_soft: Color::rgb(27, 43, 46),
    sidebar_bg: Color::rgb(22, 27, 32),
    sidebar_active: Color::rgb(36, 47, 56),
    row_selected: Color::rgb(32, 43, 52),
    row_selected_border: Color::rgb(64, 86, 100),
    badge_red: Color::rgb(205, 137, 140),
    danger_soft: Color::rgb(53, 32, 36),
    danger_soft_text: Color::rgb(205, 137, 140),
    modal_clear: Color::rgba(0, 0, 0, 0),
    modal_shade: Color::rgba(4, 6, 9, 140),
};

/// Light palette with a cool off-white canvas and equally restrained tints.
pub const LIGHT: ThemePalette = ThemePalette {
    bg: Color::rgb(247, 248, 249),
    surface: Color::rgb(255, 255, 255),
    surface2: Color::rgb(238, 241, 243),
    border: Color::rgb(213, 220, 224),
    text: Color::rgb(35, 42, 47),
    muted: Color::rgb(94, 107, 117),
    accent: Color::rgb(70, 111, 133),
    accent_dim: Color::rgb(220, 232, 237),
    green: Color::rgb(58, 116, 86),
    red: Color::rgb(155, 61, 69),
    amber: Color::rgb(133, 105, 54),
    white: Color::rgb(255, 255, 255),
    disabled: Color::rgb(145, 154, 161),
    accent_hover: Color::rgb(58, 95, 115),
    status_blue: Color::rgb(61, 105, 133),
    status_purple: Color::rgb(113, 91, 137),
    status_orange: Color::rgb(155, 100, 67),
    status_green: Color::rgb(66, 128, 94),
    status_gold: Color::rgb(117, 90, 44),
    status_done: Color::rgb(58, 116, 86),
    status_error: Color::rgb(170, 77, 84),
    status_cyan: Color::rgb(48, 109, 115),
    status_blue_soft: Color::rgb(231, 239, 244),
    status_purple_soft: Color::rgb(239, 234, 243),
    status_gold_soft: Color::rgb(244, 239, 227),
    status_done_soft: Color::rgb(229, 240, 233),
    status_cyan_soft: Color::rgb(227, 240, 241),
    sidebar_bg: Color::rgb(240, 243, 244),
    sidebar_active: Color::rgb(222, 231, 234),
    row_selected: Color::rgb(228, 236, 239),
    row_selected_border: Color::rgb(190, 208, 216),
    badge_red: Color::rgb(170, 77, 84),
    danger_soft: Color::rgb(248, 232, 233),
    danger_soft_text: Color::rgb(170, 77, 84),
    modal_clear: Color::rgba(0, 0, 0, 0),
    modal_shade: Color::rgba(4, 6, 9, 140),
};

/// Palette lookup. `System` falls back to light when no OS preference is
/// available.
pub fn palette(theme: ThemeId) -> &'static ThemePalette {
    match theme {
        ThemeId::Dark => &DARK,
        ThemeId::Light | ThemeId::System => &LIGHT,
    }
}

/// Resolve `System` against a detected preference, then look up the palette.
pub fn palette_resolved(theme: ThemeId, system_is_dark: bool) -> &'static ThemePalette {
    palette(theme.resolved(system_is_dark))
}

/// Black or white text with WCAG AA contrast
/// against an opaque sRGB background.
pub fn contrast_ink(background: Color) -> Color {
    if background.relative_luminance() >= 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast_ratio(first: Color, second: Color) -> f64 {
        let light = first.relative_luminance().max(second.relative_luminance());
        let dark = first.relative_luminance().min(second.relative_luminance());
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn dark_palette_defines_the_low_glare_product_surface() {
        assert_eq!(DARK.bg, Color::rgb(19, 23, 28));
        assert_eq!(DARK.surface, Color::rgb(24, 29, 35));
        assert_eq!(DARK.surface2, Color::rgb(32, 39, 47));
        assert_eq!(DARK.border, Color::rgb(54, 64, 74));
        assert_eq!(DARK.text, Color::rgb(225, 230, 234));
        assert_eq!(DARK.muted, Color::rgb(148, 159, 170));
        assert_eq!(DARK.accent, Color::rgb(115, 157, 179));
        assert_eq!(DARK.accent_dim, Color::rgb(38, 54, 65));
        assert_eq!(DARK.disabled, Color::rgb(103, 116, 129));
        assert_eq!(DARK.accent_hover, Color::rgb(137, 177, 197));
        assert_eq!(DARK.row_selected, Color::rgb(32, 43, 52));
        assert_eq!(DARK.row_selected_border, Color::rgb(64, 86, 100));
        assert_ne!(DARK.text, Color::WHITE);
    }

    #[test]
    fn light_palette_defines_the_matching_product_surface() {
        assert_eq!(LIGHT.bg, Color::rgb(247, 248, 249));
        assert_eq!(LIGHT.surface, Color::rgb(255, 255, 255));
        assert_eq!(LIGHT.surface2, Color::rgb(238, 241, 243));
        assert_eq!(LIGHT.border, Color::rgb(213, 220, 224));
        assert_eq!(LIGHT.text, Color::rgb(35, 42, 47));
        assert_eq!(LIGHT.muted, Color::rgb(94, 107, 117));
        assert_eq!(LIGHT.accent, Color::rgb(70, 111, 133));
        assert_eq!(LIGHT.accent_dim, Color::rgb(220, 232, 237));
        assert_eq!(LIGHT.status_error, Color::rgb(170, 77, 84));
        assert_eq!(LIGHT.sidebar_bg, Color::rgb(240, 243, 244));
        assert_eq!(LIGHT.row_selected, Color::rgb(228, 236, 239));
    }

    #[test]
    fn status_tints_are_readable_in_both_themes() {
        for palette in [&DARK, &LIGHT] {
            assert!(contrast_ratio(palette.text, palette.bg) >= 7.0);
            assert!(contrast_ratio(palette.muted, palette.bg) >= 4.5);
            for (foreground, background) in [
                (palette.status_blue, palette.status_blue_soft),
                (palette.status_purple, palette.status_purple_soft),
                (palette.status_gold, palette.status_gold_soft),
                (palette.status_done, palette.status_done_soft),
                (palette.status_cyan, palette.status_cyan_soft),
                (palette.status_error, palette.danger_soft),
            ] {
                assert!(
                    contrast_ratio(foreground, background) >= 4.5,
                    "{foreground} on {background} must meet WCAG AA"
                );
            }
        }
    }

    #[test]
    fn modal_tokens_match_across_both_themes() {
        assert_eq!(DARK.modal_clear, Color::rgba(0, 0, 0, 0));
        assert_eq!(DARK.modal_shade, Color::rgba(4, 6, 9, 140));
        assert_eq!(LIGHT.modal_clear, DARK.modal_clear);
        assert_eq!(LIGHT.modal_shade, DARK.modal_shade);
    }

    #[test]
    fn theme_text_round_trips_and_unknown_falls_back_to_system() {
        for theme in [ThemeId::System, ThemeId::Light, ThemeId::Dark] {
            assert_eq!(ThemeId::from_text(theme.as_text()), theme);
        }
        assert_eq!(ThemeId::from_text("sepia"), ThemeId::System);
        assert_eq!(ThemeId::from_text(""), ThemeId::System);
    }

    #[test]
    fn system_palette_falls_back_to_light() {
        assert_eq!(palette(ThemeId::System), &LIGHT);
        assert_eq!(palette(ThemeId::Light), &LIGHT);
        assert_eq!(palette(ThemeId::Dark), &DARK);
        assert_eq!(palette_resolved(ThemeId::System, false), &LIGHT);
        assert_eq!(palette_resolved(ThemeId::System, true), &DARK);
        assert_eq!(palette_resolved(ThemeId::Light, true), &LIGHT);
    }

    #[test]
    fn contrast_ink_uses_wcag_threshold() {
        assert_eq!(contrast_ink(Color::WHITE), Color::BLACK);
        assert_eq!(contrast_ink(Color::BLACK), Color::WHITE);
        assert_eq!(contrast_ink(LIGHT.bg), Color::BLACK);
        assert_eq!(contrast_ink(DARK.bg), Color::WHITE);
        // Mid gray is above the 0.179 luminance threshold.
        assert_eq!(contrast_ink(Color::rgb(128, 128, 128)), Color::BLACK);
        assert_eq!(contrast_ink(Color::rgb(60, 60, 60)), Color::WHITE);
    }
}
