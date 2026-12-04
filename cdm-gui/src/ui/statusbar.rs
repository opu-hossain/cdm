//! Bottom status bar: daemon connection, collection summary, and version.
//!
//! The bar spans the window below both the sidebar and the main pane, so the
//! connection state and build identity stay visible everywhere.

use crate::model::AppModel;
use gpui_kit::component::{ActiveTheme as _, status_bar::StatusBar};
use gpui_kit::{Context, Hsla, IntoElement, div, prelude::*, relative};

use super::RootView;

/// Render the persistent window status bar.
pub(super) fn status_bar(model: &AppModel, cx: &Context<RootView>) -> impl IntoElement {
    let dot: Hsla = if model.connected {
        cx.theme().success
    } else {
        cx.theme().danger
    };
    let state = if model.connected {
        "Connected"
    } else {
        "Disconnected"
    };
    let summary = format!(
        "{} downloads · {} active",
        model.total_count(),
        model.active_count()
    );
    let version = format!("cdm {}", env!("CDM_VERSION"));

    div()
        .id("status-bar")
        .w_full()
        .flex_shrink_0()
        .debug_selector(|| "status-bar".to_string())
        .child(
            StatusBar::new()
                .w_full()
                .left(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().size_2().rounded_full().bg(dot).flex_shrink_0())
                        .child(div().line_height(relative(1.0)).child(state)),
                )
                .right(summary)
                .right(version),
        )
}
