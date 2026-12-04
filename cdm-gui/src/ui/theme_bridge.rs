//! Bridge between the product palette in [`crate::theme`] and GPUI Kit's
//! semantic theme.
//!
//! `theme.rs` stays pure product data. This module is the only place that
//! knows how those palette entries become GPUI Kit roles, so widgets can read
//! `cx.theme()` instead of consulting a thread-local palette.

use crate::theme::{Color, ThemeId, ThemePalette, palette_resolved};
use gpui_kit::component::{Theme, ThemeColor, ThemeMode};
use gpui_kit::{App, Hsla, WindowAppearance, px, rgba};

use super::{FONT_FAMILY, MONO_FONT_FAMILY};

/// Product base font size. This becomes the window `rem`, so component sizes
/// and future rem-based spacing all share one zoom axis.
pub(crate) const BASE_FONT_SIZE: f32 = 14.0;
/// Product control radius.
pub(crate) const RADIUS: f32 = 6.0;
/// Product dialog/sheet radius.
pub(crate) const RADIUS_LG: f32 = 10.0;

/// Whether an OS window appearance should use the dark palette.
pub(crate) fn appearance_is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Resolve the persisted `system|light|dark` setting to a GPUI Kit mode.
pub(crate) fn mode_for(theme: ThemeId, system_is_dark: bool) -> ThemeMode {
    match theme.resolved(system_is_dark) {
        ThemeId::Dark => ThemeMode::Dark,
        ThemeId::Light | ThemeId::System => ThemeMode::Light,
    }
}

/// Install the product palette for `theme` into the global GPUI Kit theme.
///
/// The mode is loaded first because [`Theme::change`] replaces the colors with
/// the registered theme for that mode. The palette edit runs afterwards so the
/// product colors are the final value.
pub(crate) fn apply(theme: ThemeId, system_is_dark: bool, cx: &mut App) -> ThemeMode {
    let mode = mode_for(theme, system_is_dark);
    if Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }

    let palette = palette_resolved(theme, system_is_dark);
    let colors = theme_colors(palette, mode.is_dark());
    Theme::update(cx, |theme| {
        theme.colors = colors;
        theme.font_family = FONT_FAMILY.into();
        theme.mono_font_family = MONO_FONT_FAMILY.into();
        theme.font_size = px(BASE_FONT_SIZE);
        theme.radius = px(RADIUS);
        theme.radius_lg = px(RADIUS_LG);
    });
    mode
}

/// Convert the pure palette to GPUI Kit's semantic color roles.
///
/// `dark` selects the component defaults used as a base for roles this product
/// palette does not name. Every role that participates in the app is assigned
/// explicitly below.
pub(crate) fn theme_colors(palette: &ThemePalette, dark: bool) -> ThemeColor {
    let mut colors = if dark {
        *ThemeColor::dark()
    } else {
        *ThemeColor::light()
    };

    let background = hsla(palette.bg);
    let surface = hsla(palette.surface);
    let surface_2 = hsla(palette.surface2);
    let border = hsla(palette.border);
    let foreground = hsla(palette.text);
    let muted_foreground = hsla(palette.muted);
    let primary = hsla(palette.accent);
    let primary_hover = hsla(palette.accent_hover);
    let primary_foreground = hsla(crate::theme::contrast_ink(palette.accent));
    let selection = hsla(palette.accent_dim);
    let sidebar_accent = hsla(palette.sidebar_active);
    let white = hsla(palette.white);
    let success = hsla(palette.status_done);
    let success_hover = hsla(palette.status_green);
    let success_foreground = hsla(crate::theme::contrast_ink(palette.status_done));
    let danger = hsla(palette.status_error);
    let danger_hover = hsla(palette.red);
    let danger_foreground = hsla(crate::theme::contrast_ink(palette.status_error));
    let warning = hsla(palette.amber);
    let warning_hover = hsla(palette.status_gold);
    let warning_foreground = hsla(crate::theme::contrast_ink(palette.amber));
    let info = hsla(palette.status_blue);
    let info_foreground = hsla(crate::theme::contrast_ink(palette.status_blue));
    let overlay = hsla(palette.modal_shade);
    let transparent = hsla(palette.modal_clear);

    colors.background = background;
    colors.foreground = foreground;
    colors.popover = surface;
    colors.popover_foreground = foreground;
    colors.primary = primary;
    colors.primary_foreground = primary_foreground;
    colors.primary_hover = primary_hover;
    colors.primary_active = primary_hover;
    colors.secondary = surface_2;
    colors.secondary_foreground = foreground;
    colors.secondary_hover = border;
    colors.secondary_active = border;
    colors.muted = surface_2;
    colors.muted_foreground = muted_foreground;
    colors.accent = selection;
    colors.accent_foreground = foreground;
    colors.danger = danger;
    colors.danger_hover = danger_hover;
    colors.danger_active = danger_hover;
    colors.danger_foreground = danger_foreground;
    colors.success = success;
    colors.success_hover = success_hover;
    colors.success_active = success_hover;
    colors.success_foreground = success_foreground;
    colors.warning = warning;
    colors.warning_hover = warning_hover;
    colors.warning_active = warning;
    colors.warning_foreground = warning_foreground;
    colors.info = info;
    colors.info_hover = info;
    colors.info_active = info;
    colors.info_foreground = info_foreground;
    colors.border = border;
    colors.input = border;
    colors.ring = primary;
    colors.selection = selection;
    colors.caret = primary;
    colors.link = primary;
    colors.link_hover = primary_hover;
    colors.link_active = primary;
    colors.overlay = overlay;
    colors.window_border = border;
    colors.drag_border = primary;
    colors.drop_target = selection;

    colors.group_box = surface;
    colors.group_box_foreground = foreground;
    colors.accordion = surface;
    colors.description_list_label = surface_2;
    colors.description_list_label_foreground = foreground;

    colors.sidebar = hsla(palette.sidebar_bg);
    colors.sidebar_foreground = foreground;
    colors.sidebar_border = border;
    colors.sidebar_accent = sidebar_accent;
    colors.sidebar_accent_foreground = foreground;
    colors.sidebar_primary = primary;
    colors.sidebar_primary_foreground = primary_foreground;

    colors.status_bar = background;
    colors.status_bar_border = border;
    colors.title_bar = background;
    colors.title_bar_border = border;

    colors.tab = transparent;
    colors.tab_active = surface_2;
    colors.tab_active_foreground = foreground;
    colors.tab_bar = surface;
    colors.tab_bar_segmented = surface_2;
    colors.tab_foreground = muted_foreground;

    colors.list = background;
    colors.list_hover = surface_2;
    colors.list_active = hsla(palette.row_selected);
    colors.list_active_border = hsla(palette.row_selected_border);
    colors.list_even = background;
    colors.list_head = background;
    colors.list_highlight_foreground = primary;

    colors.table = background;
    colors.table_hover = surface_2;
    colors.table_active = hsla(palette.row_selected);
    colors.table_active_border = hsla(palette.row_selected_border);
    colors.table_even = background;
    colors.table_head = surface;
    colors.table_head_foreground = muted_foreground;
    colors.table_foot = surface;
    colors.table_foot_foreground = muted_foreground;
    colors.table_row_border = border;

    colors.button = surface_2;
    colors.button_foreground = foreground;
    colors.button_hover = border;
    colors.button_active = border;
    colors.button_primary = primary;
    colors.button_primary_foreground = primary_foreground;
    colors.button_primary_hover = primary_hover;
    colors.button_primary_active = primary_hover;
    colors.button_secondary = surface_2;
    colors.button_secondary_foreground = foreground;
    colors.button_secondary_hover = border;
    colors.button_secondary_active = border;
    colors.button_danger = danger;
    colors.button_danger_foreground = danger_foreground;
    colors.button_danger_hover = danger_hover;
    colors.button_danger_active = danger_hover;
    colors.button_success = success;
    colors.button_success_foreground = success_foreground;
    colors.button_success_hover = success_hover;
    colors.button_success_active = success_hover;
    colors.button_warning = warning;
    colors.button_warning_foreground = warning_foreground;
    colors.button_warning_hover = warning_hover;
    colors.button_warning_active = warning;
    colors.button_info = info;
    colors.button_info_foreground = info_foreground;
    colors.button_info_hover = info;
    colors.button_info_active = info;

    colors.progress_bar = primary;
    colors.scrollbar = background;
    colors.scrollbar_thumb = border;
    colors.scrollbar_thumb_hover = muted_foreground;
    colors.skeleton = surface_2;
    colors.slider_bar = surface_2;
    colors.slider_thumb = primary;
    colors.switch = border;
    colors.switch_thumb = white;

    colors.chart_1 = primary;
    colors.chart_2 = info;
    colors.chart_3 = hsla(palette.status_purple);
    colors.chart_4 = hsla(palette.status_orange);
    colors.chart_5 = hsla(palette.status_gold);
    colors.chart_bullish = success;
    colors.chart_bearish = danger;
    colors.chart_grid = border;

    colors.red = hsla(palette.badge_red);
    colors.red_light = hsla(palette.danger_soft);
    colors.green = success;
    colors.green_light = hsla(palette.status_done_soft);
    colors.blue = info;
    colors.blue_light = hsla(palette.status_blue_soft);
    colors.yellow = warning_hover;
    colors.yellow_light = hsla(palette.status_gold_soft);
    colors.magenta = hsla(palette.status_purple);
    colors.magenta_light = hsla(palette.status_purple_soft);
    colors.cyan = hsla(palette.status_cyan);
    colors.cyan_light = hsla(palette.status_cyan_soft);

    colors
}

fn hsla(value: Color) -> Hsla {
    rgba(u32::from_be_bytes([value.r, value.g, value.b, value.a])).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{DARK, LIGHT};

    #[test]
    fn window_appearance_maps_to_dark_mode() {
        assert!(!appearance_is_dark(WindowAppearance::Light));
        assert!(!appearance_is_dark(WindowAppearance::VibrantLight));
        assert!(appearance_is_dark(WindowAppearance::Dark));
        assert!(appearance_is_dark(WindowAppearance::VibrantDark));
    }

    #[test]
    fn persisted_theme_resolves_through_theme_mode() {
        assert_eq!(mode_for(ThemeId::Dark, false), ThemeMode::Dark);
        assert_eq!(mode_for(ThemeId::Light, true), ThemeMode::Light);
        assert_eq!(mode_for(ThemeId::System, true), ThemeMode::Dark);
        assert_eq!(mode_for(ThemeId::System, false), ThemeMode::Light);
    }

    #[test]
    fn dark_palette_maps_to_semantic_roles() {
        let colors = theme_colors(&DARK, true);

        assert_eq!(colors.background, hsla(DARK.bg));
        assert_eq!(colors.foreground, hsla(DARK.text));
        assert_eq!(colors.popover, hsla(DARK.surface));
        assert_eq!(colors.popover_foreground, hsla(DARK.text));
        assert_eq!(colors.muted_foreground, hsla(DARK.muted));
        assert_eq!(colors.border, hsla(DARK.border));
        assert_eq!(colors.primary, hsla(DARK.accent));
        assert_eq!(colors.primary_hover, hsla(DARK.accent_hover));
        assert_eq!(colors.sidebar, hsla(DARK.sidebar_bg));
        assert_eq!(colors.sidebar_accent, hsla(DARK.sidebar_active));
        assert_eq!(colors.list_active, hsla(DARK.row_selected));
        assert_eq!(colors.list_active_border, hsla(DARK.row_selected_border));
        assert_eq!(colors.status_bar, hsla(DARK.bg));
        assert_eq!(colors.success, hsla(DARK.status_done));
        assert_eq!(colors.danger, hsla(DARK.status_error));
        assert_eq!(colors.warning, hsla(DARK.amber));
        assert_eq!(colors.info, hsla(DARK.status_blue));
        assert_eq!(colors.overlay, hsla(DARK.modal_shade));
        assert_eq!(colors.selection, hsla(DARK.accent_dim));
        assert_eq!(colors.tab, hsla(DARK.modal_clear));
    }

    #[test]
    fn light_palette_maps_to_the_same_roles() {
        let colors = theme_colors(&LIGHT, false);

        assert_eq!(colors.background, hsla(LIGHT.bg));
        assert_eq!(colors.foreground, hsla(LIGHT.text));
        assert_eq!(colors.popover, hsla(LIGHT.surface));
        assert_eq!(colors.muted_foreground, hsla(LIGHT.muted));
        assert_eq!(colors.border, hsla(LIGHT.border));
        assert_eq!(colors.primary, hsla(LIGHT.accent));
        assert_eq!(colors.sidebar_accent, hsla(LIGHT.sidebar_active));
        assert_eq!(colors.status_bar_border, hsla(LIGHT.border));
        assert_eq!(colors.success, hsla(LIGHT.status_done));
        assert_eq!(colors.danger, hsla(LIGHT.status_error));
        assert_eq!(colors.warning, hsla(LIGHT.amber));
        assert_eq!(colors.info, hsla(LIGHT.status_blue));
    }

    #[gpui_kit::test]
    fn applying_the_palette_reaches_semantic_tokens(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            apply(ThemeId::Dark, false, cx);

            let theme = Theme::global(cx);
            assert_eq!(theme.mode, ThemeMode::Dark);
            assert_eq!(theme.background, hsla(DARK.bg));
            assert_eq!(theme.foreground, hsla(DARK.text));
            assert_eq!(theme.muted_foreground, hsla(DARK.muted));
            assert_eq!(theme.border, hsla(DARK.border));
            assert_eq!(theme.primary, hsla(DARK.accent));
            assert_eq!(theme.danger, hsla(DARK.status_error));
            assert_eq!(theme.success, hsla(DARK.status_done));
            assert_eq!(theme.warning, hsla(DARK.amber));
            assert_eq!(theme.font_family, FONT_FAMILY);
            assert_eq!(theme.mono_font_family, MONO_FONT_FAMILY);
            assert_eq!(theme.font_size, px(BASE_FONT_SIZE));

            let tokens = theme.semantic_tokens();
            assert_eq!(tokens.colors.background, hsla(DARK.bg));
            assert_eq!(tokens.colors.foreground, hsla(DARK.text));
            assert_eq!(tokens.colors.surface, hsla(DARK.surface));
            assert_eq!(tokens.colors.muted_foreground, hsla(DARK.muted));
            assert_eq!(tokens.colors.border, hsla(DARK.border));
            assert_eq!(tokens.colors.primary, hsla(DARK.accent));
            assert_eq!(tokens.colors.destructive, hsla(DARK.status_error));

            apply(ThemeId::Light, false, cx);
            let theme = Theme::global(cx);
            assert_eq!(theme.mode, ThemeMode::Light);
            assert_eq!(theme.background, hsla(LIGHT.bg));
            assert_eq!(theme.foreground, hsla(LIGHT.text));
            assert_eq!(theme.semantic_tokens().colors.background, hsla(LIGHT.bg));
        });
    }
}
