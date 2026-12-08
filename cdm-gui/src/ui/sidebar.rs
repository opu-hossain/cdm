//! Navigation sidebar: the four primary destinations and storage usage.
//!
//! The shell, section headers, row states, and hover behavior come from GPUI
//! Kit's `Sidebar` family. Keyboard movement between destinations is owned
//! here because the sidebar is one focus target: arrow/Home/End move the
//! cursor recorded in [`RootView`] and Enter/Space apply it, so the whole list
//! stays a single tab stop instead of four.

use crate::model::{AppModel, StorageVolume, Tab, format_bytes, total_storage};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    label::Label,
    progress::Progress,
    sidebar::{Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem},
    table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow},
    v_flex,
};
use gpui_kit::{
    Context, FocusHandle, FontWeight, IntoElement, ParentElement, Role, Styled,
    TestSupportExt as _, Window, div, prelude::*, px, rems,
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
            None,
            filter.tab() == Tab::All,
            cx,
        ),
        nav_item(
            &state,
            SidebarTarget::Status(Tab::Downloading),
            "Downloading",
            IconName::Download,
            Some(model.tab_count(Tab::Downloading)),
            filter.tab() == Tab::Downloading,
            cx,
        ),
        nav_item(
            &state,
            SidebarTarget::Status(Tab::Completed),
            "Completed",
            IconName::CircleCheck,
            None,
            filter.tab() == Tab::Completed,
            cx,
        ),
        nav_item(
            &state,
            SidebarTarget::Settings,
            "Settings",
            IconName::Settings,
            None,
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

/// One destination row with an optional count badge.
fn nav_item(
    state: &NavState,
    target: SidebarTarget,
    label: &str,
    icon: IconName,
    count: Option<usize>,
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
                let tint = tokens::Tint::neutral(app);
                div()
                    .id("sidebar-count")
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
fn storage_footer(model: &AppModel, cx: &mut Context<RootView>) -> impl IntoElement {
    let usage = model.storage.as_deref().map(total_storage);
    let capacity = match usage {
        Some(usage) if usage.total() > 0 => format!("{} total", format_bytes(usage.total())),
        Some(_) => "Storage unavailable".into(),
        None => "Checking storage…".into(),
    };
    let muted_foreground = cx.theme().muted_foreground;
    let foreground = cx.theme().sidebar_foreground;
    let border = cx.theme().sidebar_border;
    let usage_color = cx.theme().primary;

    div()
        .id("sidebar-storage")
        .debug_selector(|| "sidebar-storage".to_string())
        .w_full()
        .pt_2()
        .border_t_1()
        .border_color(border)
        .child(
            Button::new("storage-details-trigger")
                .ghost()
                .small()
                .w_full()
                .h_auto()
                .py_2()
                .accessibility_label(format!("Storage details, {capacity}"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.refresh_storage(cx);
                    let view = cx.entity().downgrade();
                    window.open_dialog(cx, move |dialog, window, cx| {
                        let volumes = view
                            .read_with(cx, |this, _| this.model.storage.clone())
                            .ok()
                            .flatten();
                        dialog
                            .title("Storage details")
                            .w(rems(38.).to_pixels(window.rem_size()))
                            .child(storage_details(
                                volumes.as_deref(),
                                cx.theme().muted_foreground,
                            ))
                            .footer(
                                DialogFooter::new().child(
                                    Button::new("close-storage-details")
                                        .label("Close")
                                        .on_click(|_, window, cx| window.close_dialog(cx)),
                                ),
                            )
                    });
                }))
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    Label::new("Storage")
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(foreground),
                                )
                                .child(
                                    Icon::new(IconName::ChevronRight)
                                        .xsmall()
                                        .text_color(muted_foreground),
                                ),
                        )
                        .child(
                            Label::new(capacity)
                                .id("storage-total")
                                .text_xs()
                                .text_color(muted_foreground),
                        )
                        .when_some(usage.filter(|usage| usage.total() > 0), |body, usage| {
                            body.child(
                                div()
                                    .id("storage-usage-track")
                                    .debug_selector(|| "storage-usage-track".to_string())
                                    .w_full()
                                    .child(
                                        Progress::new("storage-usage")
                                            .xsmall()
                                            .value(usage.used_percent())
                                            .color(usage_color)
                                            .accessibility_label("Used storage"),
                                    ),
                            )
                            .child(
                                Label::new(format!(
                                    "{} available",
                                    format_bytes(usage.available())
                                ))
                                .text_xs()
                                .text_color(muted_foreground),
                            )
                        }),
                ),
        )
}

fn storage_details(volumes: Option<&[StorageVolume]>, muted: gpui_kit::Hsla) -> impl IntoElement {
    let body = div().id("storage-details").w_full();
    let Some(volumes) = volumes else {
        return body.child(Label::new("Checking storage…").text_color(muted));
    };
    if volumes.is_empty() {
        return body
            .child(Label::new("No local storage information is available.").text_color(muted));
    }
    let capacity_width = rems(7.5);
    body.child(
        Table::new()
            .small()
            .accessibility_label("Mounted filesystems")
            .child(
                TableHeader::new().child(
                    TableRow::new()
                        .child(TableHead::new().flex_1().child("Mount point"))
                        .child(
                            TableHead::new()
                                .w(capacity_width)
                                .flex_shrink_0()
                                .text_right()
                                .child("Used"),
                        )
                        .child(
                            TableHead::new()
                                .w(capacity_width)
                                .flex_shrink_0()
                                .text_right()
                                .child("Available"),
                        ),
                ),
            )
            .child(TableBody::new().children(volumes.iter().map(|volume| {
                let usage = volume.usage();
                TableRow::new()
                    .child(
                        TableCell::new().flex_1().overflow_hidden().child(
                            v_flex()
                                .min_w_0()
                                .w_full()
                                .child(Label::new(volume.mount_point().to_string()).truncate())
                                .child(
                                    Label::new(volume.source().to_string())
                                        .text_xs()
                                        .text_color(muted)
                                        .truncate(),
                                ),
                        ),
                    )
                    .child(
                        TableCell::new()
                            .w(capacity_width)
                            .flex_shrink_0()
                            .text_right()
                            .child(
                                Label::new(format_bytes(usage.used()))
                                    .font_family(super::MONO_FONT_FAMILY),
                            ),
                    )
                    .child(
                        TableCell::new()
                            .w(capacity_width)
                            .flex_shrink_0()
                            .text_right()
                            .child(
                                Label::new(format_bytes(usage.available()))
                                    .font_family(super::MONO_FONT_FAMILY),
                            ),
                    )
            }))),
    )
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
    fn only_the_downloading_badge_follows_the_model(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        let (all, downloading, completed) = view.read_with(cx, |view, _| {
            (
                view.model.tab_count(Tab::All),
                view.model.tab_count(Tab::Downloading),
                view.model.tab_count(Tab::Completed),
            )
        });
        cx.update(|window, _| {
            let sidebar = window.within("sidebar");
            assert!(
                sidebar
                    .try_find_by_label(&format!("All downloads: {all}"))
                    .is_none()
            );
            assert!(
                sidebar
                    .try_find_by_label(&format!("Completed: {completed}"))
                    .is_none()
            );
            assert!(
                sidebar
                    .try_find_by_label(&format!("Downloading: {downloading}"))
                    .is_some()
            );
        });

        view.update(cx, |view, cx| {
            view.model.downloads.remove_row(2);
            cx.notify();
        });
        draw(cx);
        let label = format!("Downloading: {}", downloading - 1);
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

    #[gpui_kit::test]
    fn storage_button_shows_total_and_opens_partition_details(cx: &mut TestAppContext) {
        let (_view, cx) = crate::ui::add_root_window(cx);
        draw(cx);
        cx.update(|window, cx| {
            assert_eq!(window.find("storage-total").value(), Some("768.0 GB total"));
            window.click("storage-details-trigger", cx);
        });
        draw(cx);
        cx.update(|window, _| {
            let details = window.within("storage-details");
            assert!(details.try_find_by_label("Mounted filesystems").is_some());
            let values = details.find_all_by_role(Role::Label);
            for text in ["/", "/home", "112.0 GB", "128.0 GB", "224.0 GB", "256.0 GB"] {
                assert!(
                    values.iter().any(|value| value.value() == Some(text)),
                    "missing {text}"
                );
            }
        });
        cx.update(|window, cx| window.click("close-storage-details", cx));
        draw(cx);
        cx.update(|window, _| assert!(window.try_find("close-storage-details").is_none()));
    }
}
