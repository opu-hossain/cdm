//! Dismissible update banner.
//!
//! The banner is a passive notification. All update state and network policy
//! live in the daemon; clicking "Check again" sends `MSG_UPDATE_CHECK_V1`.

use std::process::{Command, Stdio};

use gpui::{Context, Div, FontWeight, MouseButton, Stateful, div, prelude::*, px};

use crate::model::AppModel;

use super::{RootView, color, colors};

/// Render the banner when a newer release is available and not dismissed.
pub(super) fn update_banner(
    model: &AppModel,
    dismissed: Option<&str>,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    let status = model.update.as_ref()?;
    if !status.banner_visible() || dismissed == Some(status.latest_version.as_str()) {
        return None;
    }
    let palette = colors();
    let guidance = status.guidance();
    Some(
        div()
            .id("update-banner")
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .py(px(9.))
            .flex_shrink_0()
            .bg(color(palette.surface2))
            .border_b_1()
            .border_color(color(palette.border))
            .debug_selector(|| "update-banner".to_string())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .child(status.banner_text()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(color(palette.muted))
                            .child(guidance),
                    ),
            )
            .child(banner_button("update-banner-notes", "Release notes", cx, {
                let notes = status.notes_url.clone();
                move |_, _| open_url(&notes)
            }))
            .child(banner_button(
                "update-banner-check",
                "Check again",
                cx,
                |this, cx| this.check_for_updates(true, cx),
            ))
            .child(banner_button(
                "update-banner-dismiss",
                "Dismiss",
                cx,
                |this, cx| this.dismiss_update_banner(cx),
            )),
    )
}

fn banner_button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<RootView>,
    action: impl Fn(&mut RootView, &mut Context<RootView>) + 'static,
) -> Stateful<Div> {
    let palette = colors();
    div()
        .id(id)
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(color(palette.surface))
        .text_color(color(palette.text))
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|style| style.bg(color(palette.border)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                action(this, cx);
                cx.stop_propagation();
            }),
        )
        .debug_selector(move || id.to_string())
        .child(label)
}

/// Open a release-notes URL with the desktop opener.
fn open_url(url: &str) {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UpdateStatus;
    use gpui::{Modifiers, TestAppContext};

    fn draw(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn show_available(view: &mut RootView) {
        view.model.update = Some(UpdateStatus {
            ok: true,
            checked: true,
            available: true,
            current_version: "0.3.1-rc1".to_string(),
            latest_version: "0.4.0".to_string(),
            notes_url: "https://example.test/releases/v0.4.0".to_string(),
            asset_url: "https://example.test/cdm.AppImage".to_string(),
            ..UpdateStatus::default()
        });
    }

    #[gpui::test]
    fn banner_shows_for_an_available_release_and_dismisses(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update(cx, |view, _| show_available(view));
        draw(cx);
        assert!(
            cx.debug_bounds("update-banner").is_some(),
            "the banner should render for an available release"
        );

        let dismiss = cx
            .debug_bounds("update-banner-dismiss")
            .expect("dismiss button is rendered");
        cx.simulate_click(dismiss.center(), Modifiers::none());
        draw(cx);
        assert!(
            cx.debug_bounds("update-banner").is_none(),
            "dismissing should hide the banner"
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.update_banner_dismissed.clone()),
            Some("0.4.0".to_string())
        );
    }

    #[gpui::test]
    fn banner_hides_when_the_build_is_up_to_date(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update(cx, |view, _| {
            view.model.update = Some(UpdateStatus {
                ok: true,
                checked: true,
                available: false,
                current_version: "0.4.0".to_string(),
                latest_version: "0.4.0".to_string(),
                ..UpdateStatus::default()
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("update-banner").is_none());
    }
}
