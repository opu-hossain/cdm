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

pub use root::RootView;

use crate::theme::{Color, ThemeId, ThemePalette, palette};
use gpui::{App, AppContext, Bounds, Rgba, WindowBounds, WindowOptions, px, rgba, size};
use std::borrow::Cow;

/// Family name resolved from `assets/fonts/LiberationSans-*.ttf`.
pub(crate) const FONT_FAMILY: &str = "Liberation Sans";

/// Converts the pure theme color into a GPUI color.
pub(crate) fn color(value: Color) -> Rgba {
    rgba(u32::from_be_bytes([value.r, value.g, value.b, value.a]))
}

/// The app currently renders the dark palette from the C UI.
pub(crate) fn colors() -> &'static ThemePalette {
    palette(ThemeId::Dark)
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
            |_, cx| cx.new(RootView::new),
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
        eprintln!("failed to load Liberation Sans: {error:#}");
    }
}
