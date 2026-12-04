//! Navigation sidebar: the four primary destinations and storage usage.
//!
//! The shell, section headers, row states, and hover behavior come from GPUI
//! Kit's `Sidebar` family. Keyboard movement between destinations is owned
//! here because the sidebar is one focus target: arrow/Home/End move the
//! cursor recorded in [`RootView`] and Enter/Space apply it, so the whole list
//! stays a single tab stop instead of four.

use crate::model::{AppModel, Tab};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    label::Label,
    progress::Progress,
    sidebar::{Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem},
    v_flex,
};
use gpui_kit::{
    Context, FocusHandle, FontWeight, IntoElement, ParentElement, Role, SharedString, Styled,
    TestSupportExt as _, Window, div, prelude::*, px,
};

use super::{RootView, SIDEBAR_WIDTH, actions, tokens};

/// A destination reachable from the sidebar.
///
/// Domain identity, not a list index: it survives filtering and refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SidebarTarget {
    Status(Tab),
    Settings,
}

/// Visual state shared by every row in one render.
#[derive(Clone)]
struct NavState {
    cursor: SidebarTarget,
    keyboard_focused: bool,
}

/// Primary navigation and storage usage. The sidebar owns the full window
/// height; the main pane starts to its right.
pub(super) fn sidebar(
    model: &AppModel,
    focus: &FocusHandle,
    cursor: SidebarTarget,
    window: &Window,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let state = NavState {
        cursor,
        keyboard_focused: focus.is_focused(window),
    };
    let filter = &model.downloads.filter;

    let items = vec![
        nav_item(
            &state,
            SidebarTarget::Status(Tab::All),
            "All downloads",
            IconName::Inbox,
            Some(model.tab_count(Tab::All)),
            "all",
            filter.tab() == Tab::All,
            cx,
        ),
        nav_item(
            &state,
            SidebarTarget::Status(Tab::Downloading),
            "Downloading",
            IconName::Download,
            Some(model.tab_count(Tab::Downloading)),
            "downloading",
            filter.tab() == Tab::Downloading,
            cx,
        ),
        nav_item(
            &state,
            SidebarTarget::Status(Tab::Completed),
            "Completed",
            IconName::CircleCheck,
            Some(model.tab_count(Tab::Completed)),
            "completed",
            filter.tab() == Tab::Completed,
            cx,
        ),
        nav_item(
            &state,
            SidebarTarget::Settings,
            "Settings",
            IconName::Settings,
            None,
            "settings",
            false,
            cx,
        ),
    ];

    div()
        .id("sidebar")
        .h_full()
        .flex_shrink_0()
        .track_focus(focus)
        .tab_stop(true)
        .key_context(actions::SIDEBAR_CONTEXT)
        .debug_selector(|| "sidebar".to_string())
        .child(
            Sidebar::new("sidebar-shell")
                .w(px(SIDEBAR_WIDTH))
                .collapsible(SidebarCollapsible::None)
                .header(brand())
                .footer(storage_footer(model, cx))
                .child(SidebarMenu::new().gap_1().children(items)),
        )
}

/// Brand header at the top of the sidebar.
fn brand() -> impl IntoElement {
    div()
        .id("sidebar-brand")
        .debug_selector(|| "sidebar-brand".to_string())
        .w_full()
        .child(
            Label::new("CDM")
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD),
        )
}

/// One destination row. `key` is stable per destination and drives the count
/// element's test selector, so tests never depend on list position.
#[allow(clippy::too_many_arguments)]
fn nav_item(
    state: &NavState,
    target: SidebarTarget,
    label: &str,
    icon: IconName,
    count: Option<usize>,
    key: &str,
    active: bool,
    cx: &mut Context<RootView>,
) -> SidebarMenuItem {
    // Keep the border on every row (transparent when unfocused) so moving the
    // keyboard cursor never shifts the label column.
    let border = if state.keyboard_focused && state.cursor == target {
        cx.theme().ring
    } else {
        cx.theme().border.opacity(0.)
    };
    let count_key = key.to_string();
    let label = label.to_string();

    SidebarMenuItem::new(label.clone())
        .icon(icon)
        .active(active)
        .border_1()
        .border_color(border)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.activate_sidebar_target(target, window, cx);
        }))
        .when_some(count.filter(|count| *count > 0), |item, count| {
            item.suffix(move |_, app| {
                let selector = format!("sidebar-count-{count_key}");
                let tint = tokens::Tint::neutral(app);
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector({
                        let selector = selector.clone();
                        move || selector.clone()
                    })
                    .role(Role::Label)
                    .aria_label(format!("{label}: {count}"))
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .border_1()
                            .border_color(tint.border)
                            .bg(tint.background)
                            .text_color(tint.foreground)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(gpui_kit::relative(1.0))
                            .child(count.to_string()),
                    )
                    .test_support()
            })
        })
}

/// Storage usage at the bottom of the sidebar.
fn storage_footer(model: &AppModel, cx: &Context<RootView>) -> impl IntoElement {
    let percent = model.storage_used_percent.clamp(0.0, 100.0);
    let muted_foreground = cx.theme().muted_foreground;
    let foreground = cx.theme().sidebar_foreground;
    let border = cx.theme().sidebar_border;
    let usage_color = cx.theme().primary;
    let accessibility_label = if model.storage_free.is_empty() {
        format!("Storage {percent:.0}% used")
    } else {
        format!("Storage {percent:.0}% used, {} free", model.storage_free)
    };

    v_flex()
        .id("sidebar-storage")
        .debug_selector(|| "sidebar-storage".to_string())
        .w_full()
        .gap_2()
        .pt_3()
        .border_t_1()
        .border_color(border)
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(
                    Label::new("Storage")
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(foreground),
                )
                .child(
                    Label::new(format!("{percent:.0}% used"))
                        .text_xs()
                        .text_color(muted_foreground),
                ),
        )
        .child(
            div()
                .id("storage-usage-track")
                .debug_selector(|| "storage-usage-track".to_string())
                .w_full()
                .child(
                    Progress::new("storage-usage")
                        .small()
                        .value(percent)
                        .color(usage_color)
                        .accessibility_label(accessibility_label),
                ),
        )
        .when(!model.storage_free.is_empty(), |element| {
            element.child(
                Label::new(format!("{} free", model.storage_free))
                    .text_xs()
                    .text_color(muted_foreground),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tab;
    use crate::ui::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, SIDEBAR_WIDTH};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Modifiers, TestAppContext, px, size};

    fn draw(cx: &mut gpui_kit::VisualTestContext) {
        cx.update(|window, cx| window.render_frame(cx));
    }

    fn click_label(cx: &mut gpui_kit::VisualTestContext, label: &str) {
        let at = cx.update(|window, _| {
            window
                .within("sidebar")
                .find_by_label(label)
                .bounds()
                .center()
        });
        cx.simulate_click(at, Modifiers::none());
        draw(cx);
    }

    #[gpui_kit::test]
    fn sidebar_destinations_filter_the_list(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        click_label(cx, "Downloading");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.filter.tab()),
            Tab::Downloading
        );

        click_label(cx, "Completed");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.filter.tab()),
            Tab::Completed
        );

        click_label(cx, "All downloads");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.filter.tab()),
            Tab::All
        );
    }

    #[gpui_kit::test]
    fn sidebar_destinations_are_keyboard_navigable(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        // Clicking any row hands focus to the sidebar panel; the whole
        // destination list is one tab stop.
        click_label(cx, "All downloads");
        assert_eq!(
            view.read_with(cx, |view, _| view.sidebar_target),
            SidebarTarget::Status(Tab::All)
        );

        cx.update(|window, cx| window.press("down", cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.sidebar_target),
            SidebarTarget::Status(Tab::Downloading)
        );
        cx.update(|window, cx| window.press("enter", cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.filter.tab()),
            Tab::Downloading
        );

        cx.update(|window, cx| window.press("end", cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.sidebar_target),
            SidebarTarget::Settings
        );
        cx.update(|window, cx| window.press("enter", cx));
        draw(cx);
        assert!(view.read_with(cx, |view, _| view.settings_open));

        cx.update(|window, cx| window.press("escape", cx));
        cx.update(|window, cx| window.press("home", cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.sidebar_target),
            SidebarTarget::Status(Tab::All)
        );
    }

    #[gpui_kit::test]
    fn counts_follow_the_model(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        let expected = view.read_with(cx, |view, _| {
            [
                ("All downloads", view.model.tab_count(Tab::All)),
                ("Downloading", view.model.tab_count(Tab::Downloading)),
                ("Completed", view.model.tab_count(Tab::Completed)),
            ]
        });
        for (name, count) in expected {
            let label = format!("{name}: {count}");
            assert!(
                cx.update(|window, _| window.within("sidebar").try_find_by_label(&label).is_some()),
                "count badge for {label}"
            );
        }

        // A model update re-renders the counts instead of freezing the first
        // snapshot.
        let remaining = view.read_with(cx, |view, _| view.model.tab_count(Tab::All)) - 1;
        view.update(cx, |view, cx| {
            view.model.downloads.remove_row(1);
            cx.notify();
        });
        draw(cx);
        let label = format!("All downloads: {remaining}");
        assert!(
            cx.update(|window, _| window.within("sidebar").try_find_by_label(&label).is_some()),
            "updated count badge for {label}"
        );
    }

    #[gpui_kit::test]
    fn storage_footer_and_sidebar_width_survive_the_minimum_window(cx: &mut TestAppContext) {
        let (_view, cx) = crate::ui::add_root_window(cx);
        let handle = cx.windows()[0];

        cx.simulate_window_resize(handle, size(px(1180.), px(760.)));
        draw(cx);
        let wide = cx.debug_bounds("sidebar").expect("sidebar is rendered");
        assert_eq!(wide.size.width, px(SIDEBAR_WIDTH));
        assert!(cx.debug_bounds("sidebar-brand").is_some());
        assert!(cx.debug_bounds("sidebar-storage").is_some());
        let wide_track = cx
            .debug_bounds("storage-usage-track")
            .expect("storage usage track is rendered");
        assert!(wide_track.size.width > px(100.));
        assert!(wide_track.size.height > px(0.));

        cx.simulate_window_resize(handle, size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT)));
        draw(cx);
        let narrow = cx.debug_bounds("sidebar").expect("sidebar is rendered");
        assert_eq!(narrow.size.width, px(SIDEBAR_WIDTH));
        assert!(cx.debug_bounds("sidebar-storage").is_some());
        let narrow_track = cx
            .debug_bounds("storage-usage-track")
            .expect("storage usage track remains at the minimum size");
        assert_eq!(narrow_track.size.width, wide_track.size.width);
        assert!(narrow_track.size.height > px(0.));
    }
}
