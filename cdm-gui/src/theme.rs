//! Color and spacing tokens ported from `src/gui/theme.c` and
//! `src/gui/theme.h`.
//!
//! These are deliberately plain data types: no Nuklear or GPUI types leak in
//! here, so palettes can be asserted in headless tests and converted to the
//! view layer's color type at the edge.
//!
//! The palettes are byte-for-byte copies of the C tables. `ThemeId::System`
//! resolves to the light palette by default; the desktop portal lookup in
//! `theme_detect_desktop()` belongs to the platform layer.

#![allow(dead_code)] // Wired up by the GPUI views in a later migration step.

use std::fmt;

/// Straight sRGB color with 8-bit channels, matching `struct nk_color`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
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

/// Port of `ThemeId` from `theme.h`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeId {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeId {
    /// Port of `theme_from_text()`: unknown values fall back to `System`.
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

/// Port of `ThemePalette` from `theme.h`.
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
    pub modal_clear: Color,
    pub modal_shade: Color,
}

/// Dark palette from `theme.c`; keep byte-for-byte equal to the C table.
pub const DARK: ThemePalette = ThemePalette {
    bg: Color::rgb(11, 15, 20),
    surface: Color::rgb(17, 23, 34),
    surface2: Color::rgb(22, 30, 44),
    border: Color::rgb(35, 45, 61),
    text: Color::rgb(232, 236, 241),
    muted: Color::rgb(124, 138, 157),
    accent: Color::rgb(61, 157, 207),
    accent_dim: Color::rgb(31, 92, 128),
    green: Color::rgb(63, 143, 95),
    red: Color::rgb(163, 68, 72),
    amber: Color::rgb(184, 130, 63),
    white: Color::rgb(255, 255, 255),
    disabled: Color::rgb(80, 93, 111),
    accent_hover: Color::rgb(75, 171, 224),
    status_blue: Color::rgb(61, 127, 176),
    status_purple: Color::rgb(122, 95, 176),
    status_orange: Color::rgb(192, 85, 63),
    status_green: Color::rgb(63, 143, 111),
    status_gold: Color::rgb(176, 135, 61),
    status_done: Color::rgb(111, 189, 140),
    status_error: Color::rgb(224, 132, 136),
    modal_clear: Color::rgba(0, 0, 0, 0),
    modal_shade: Color::rgba(4, 6, 9, 140),
};

/// Light palette from `theme.c`; keep byte-for-byte equal to the C table.
pub const LIGHT: ThemePalette = ThemePalette {
    bg: Color::rgb(245, 247, 250),
    surface: Color::rgb(255, 255, 255),
    surface2: Color::rgb(237, 241, 245),
    border: Color::rgb(185, 197, 211),
    text: Color::rgb(23, 36, 52),
    muted: Color::rgb(82, 100, 122),
    accent: Color::rgb(18, 104, 147),
    accent_dim: Color::rgb(9, 87, 120),
    green: Color::rgb(38, 114, 69),
    red: Color::rgb(161, 63, 71),
    amber: Color::rgb(138, 92, 22),
    white: Color::rgb(255, 255, 255),
    disabled: Color::rgb(101, 117, 138),
    accent_hover: Color::rgb(15, 91, 130),
    status_blue: Color::rgb(30, 91, 143),
    status_purple: Color::rgb(99, 70, 143),
    status_orange: Color::rgb(151, 73, 43),
    status_green: Color::rgb(35, 111, 71),
    status_gold: Color::rgb(130, 89, 20),
    status_done: Color::rgb(32, 104, 62),
    status_error: Color::rgb(150, 45, 52),
    modal_clear: Color::rgba(0, 0, 0, 0),
    modal_shade: Color::rgba(4, 6, 9, 140),
};

/// Palette lookup. `System` falls back to light, matching the C fallback when
/// no desktop preference is available.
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

/// Port of `theme_contrast_ink()`: black or white text with WCAG AA contrast
/// against an opaque sRGB background.
pub fn contrast_ink(background: Color) -> Color {
    if background.relative_luminance() >= 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// Port of the `THEME_ROW_*` / `THEME_COLUMN_GAP` spacing tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub row_tight_spacer: f32,
    pub row_spacer: f32,
    pub row_wide_spacer: f32,
    pub row_caption: f32,
    pub row_label: f32,
    pub row_text: f32,
    pub row_choice: f32,
    pub row_section: f32,
    pub row_action: f32,
    pub row_button: f32,
    pub row_input: f32,
    pub row_detail: f32,
    pub row_preview: f32,
    pub column_gap: f32,
}

impl Spacing {
    pub const DEFAULT: Self = Self {
        row_tight_spacer: 8.0,
        row_spacer: 10.0,
        row_wide_spacer: 12.0,
        row_caption: 20.0,
        row_label: 22.0,
        row_text: 24.0,
        row_choice: 26.0,
        row_section: 28.0,
        row_action: 30.0,
        row_button: 32.0,
        row_input: 34.0,
        row_detail: 36.0,
        row_preview: 100.0,
        column_gap: 8.0,
    };
}

impl Default for Spacing {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_palette_matches_the_c_table() {
        assert_eq!(DARK.bg, Color::rgb(11, 15, 20));
        assert_eq!(DARK.surface, Color::rgb(17, 23, 34));
        assert_eq!(DARK.surface2, Color::rgb(22, 30, 44));
        assert_eq!(DARK.border, Color::rgb(35, 45, 61));
        assert_eq!(DARK.text, Color::rgb(232, 236, 241));
        assert_eq!(DARK.muted, Color::rgb(124, 138, 157));
        assert_eq!(DARK.accent, Color::rgb(61, 157, 207));
        assert_eq!(DARK.accent_dim, Color::rgb(31, 92, 128));
        assert_eq!(DARK.green, Color::rgb(63, 143, 95));
        assert_eq!(DARK.red, Color::rgb(163, 68, 72));
        assert_eq!(DARK.amber, Color::rgb(184, 130, 63));
        assert_eq!(DARK.disabled, Color::rgb(80, 93, 111));
        assert_eq!(DARK.accent_hover, Color::rgb(75, 171, 224));
    }

    #[test]
    fn light_palette_matches_the_c_table() {
        assert_eq!(LIGHT.bg, Color::rgb(245, 247, 250));
        assert_eq!(LIGHT.surface, Color::rgb(255, 255, 255));
        assert_eq!(LIGHT.surface2, Color::rgb(237, 241, 245));
        assert_eq!(LIGHT.border, Color::rgb(185, 197, 211));
        assert_eq!(LIGHT.text, Color::rgb(23, 36, 52));
        assert_eq!(LIGHT.muted, Color::rgb(82, 100, 122));
        assert_eq!(LIGHT.accent, Color::rgb(18, 104, 147));
        assert_eq!(LIGHT.accent_dim, Color::rgb(9, 87, 120));
        assert_eq!(LIGHT.status_error, Color::rgb(150, 45, 52));
    }

    #[test]
    fn status_and_modal_tokens_match_the_c_table() {
        assert_eq!(DARK.status_blue, Color::rgb(61, 127, 176));
        assert_eq!(DARK.status_purple, Color::rgb(122, 95, 176));
        assert_eq!(DARK.status_orange, Color::rgb(192, 85, 63));
        assert_eq!(DARK.status_green, Color::rgb(63, 143, 111));
        assert_eq!(DARK.status_gold, Color::rgb(176, 135, 61));
        assert_eq!(DARK.status_done, Color::rgb(111, 189, 140));
        assert_eq!(DARK.status_error, Color::rgb(224, 132, 136));
        assert_eq!(DARK.modal_clear, Color::TRANSPARENT);
        assert_eq!(DARK.modal_shade, Color::rgba(4, 6, 9, 140));
        assert_eq!(LIGHT.modal_shade, Color::rgba(4, 6, 9, 140));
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

    #[test]
    fn spacing_matches_the_c_enum() {
        let spacing = Spacing::DEFAULT;
        assert_eq!(spacing.row_tight_spacer, 8.0);
        assert_eq!(spacing.row_spacer, 10.0);
        assert_eq!(spacing.row_wide_spacer, 12.0);
        assert_eq!(spacing.row_caption, 20.0);
        assert_eq!(spacing.row_label, 22.0);
        assert_eq!(spacing.row_text, 24.0);
        assert_eq!(spacing.row_choice, 26.0);
        assert_eq!(spacing.row_section, 28.0);
        assert_eq!(spacing.row_action, 30.0);
        assert_eq!(spacing.row_button, 32.0);
        assert_eq!(spacing.row_input, 34.0);
        assert_eq!(spacing.row_detail, 36.0);
        assert_eq!(spacing.row_preview, 100.0);
        assert_eq!(spacing.column_gap, 8.0);
        assert_eq!(Spacing::default(), spacing);
    }
}
