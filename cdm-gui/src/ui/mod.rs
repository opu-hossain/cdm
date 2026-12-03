//! GPUI front end for cdm.
//!
//! The window is split into the top bar, a left category/status sidebar, and
//! the download table. All state lives in [`crate::model::AppModel`]; these
//! modules only render it and forward clicks back into the model.

mod dialogs;
mod editing;
mod menu;
mod root;
mod settings;
mod sidebar;
mod table;
mod toolbar;
mod update;

pub use root::RootView;

use crate::theme::{Color, ThemeId, ThemePalette, palette};
use gpui::{
    App, AppContext, Bounds, Rgba, WindowAppearance, WindowBounds, WindowOptions, px, rgba, size,
};
use std::borrow::Cow;
use std::cell::Cell;

/// Family name resolved from `assets/fonts/LiberationSans-*.ttf`.
pub(crate) const FONT_FAMILY: &str = "Liberation Sans";

thread_local! {
    /// Palette resolved for this UI thread by [`RootView::render`]. The views
    /// are rendered on the UI thread, so a thread-local keeps parallel tests
    /// from leaking a theme into each other.
    static ACTIVE_THEME: Cell<ThemeId> = const { Cell::new(ThemeId::Dark) };
}

/// Converts the pure theme color into a GPUI color.
pub(crate) fn color(value: Color) -> Rgba {
    rgba(u32::from_be_bytes([value.r, value.g, value.b, value.a]))
}

/// Selects the palette used by the next render.
pub(crate) fn set_active_theme(theme: ThemeId) {
    ACTIVE_THEME.with(|active| active.set(theme));
}

/// The palette chosen by the most recent render. `RootView::render` resolves
/// `ui.theme` (including the system preference) before drawing the window.
pub(crate) fn colors() -> &'static ThemePalette {
    palette(ACTIVE_THEME.with(Cell::get))
}

/// Whether an OS window appearance should use the dark palette.
pub(crate) fn appearance_is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Starts the GPUI application and opens the main window.
pub fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        load_fonts(cx);

        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("CDM".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                        .detach();
                    RootView::new(cx)
                })
            },
        )
        .expect("failed to open the CDM window");
        cx.activate(true);
    });
}

fn load_fonts(cx: &App) {
    let fonts = vec![
        Cow::Borrowed(
            include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf").as_slice(),
        ),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/LiberationSans-Bold.ttf").as_slice()),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        tracing::warn!("failed to load Liberation Sans: {error:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_appearance_maps_to_dark_mode() {
        assert!(!appearance_is_dark(WindowAppearance::Light));
        assert!(!appearance_is_dark(WindowAppearance::VibrantLight));
        assert!(appearance_is_dark(WindowAppearance::Dark));
        assert!(appearance_is_dark(WindowAppearance::VibrantDark));
    }

    #[test]
    fn active_theme_selects_the_matching_palette() {
        set_active_theme(ThemeId::Light);
        assert_eq!(colors(), &crate::theme::LIGHT);
        set_active_theme(ThemeId::Dark);
        assert_eq!(colors(), &crate::theme::DARK);
    }
}
