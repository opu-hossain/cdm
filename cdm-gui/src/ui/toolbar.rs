use crate::model::{AppModel, DownloadSort, FileTypeFilter, StatusFilter, Tab};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    label::Label,
    menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
};
use gpui_kit::{
    Context, Div, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, Role,
    Stateful, Styled, TestSupportExt as _, WeakEntity, Window, div, prelude::*,
};

use super::commands::{RowCommand, command_enabled};
use super::{RootView, actions};

/// Search and download actions. This bar belongs to the main content pane;
/// settings and the theme preference remain in the sidebar's Settings view.
pub(super) fn topbar(
    view: &RootView,
    search_input: &Entity<InputState>,
    cx: &mut Context<RootView>,
) -> Stateful<Div> {
    let selected = view
        .model
        .selected_row()
        .filter(|row| view.pending_control(row.id).is_none());
    let can_pause = command_enabled(selected, RowCommand::Pause);
    let can_delete = command_enabled(selected, RowCommand::DeleteFile);
    let background = cx.theme().background;
    let border = cx.theme().border;
    let soft_danger = cx.theme().red_light;
    let danger_text = cx.theme().danger;

    div()
        .id("topbar")
        .debug_selector(|| "topbar".to_string())
        .flex()
        .items_center()
        .gap_2()
        .px_6()
        .py_3()
        .flex_shrink_0()
        .bg(background)
        .border_b_1()
        .border_color(border)
        .child(
            Input::new(search_input)
                .id("search")
                .small()
                .cleanable(true)
                .prefix(IconName::Search)
                .flex_1()
                .min_w_0()
                .max_w_96(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .ml_auto()
                .child(toolbar_slot(
                    "action-add",
                    Button::new("action-add")
                        .icon(IconName::Plus)
                        .label("Add download")
                        .small()
                        .tooltip("Add download")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.on_add_download(&actions::AddDownload, window, cx);
                        })),
                ))
                .child(toolbar_slot(
                    "action-pause",
                    Button::new("action-pause")
                        .icon(IconName::Pause)
                        .label("Pause")
                        .small()
                        .tooltip("Pause the selected download")
                        .disabled(!can_pause)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(id) = this.model.downloads.selected_id() {
                                this.run_row_command(id, RowCommand::Pause, window, cx);
                            }
                        })),
                ))
                .child(toolbar_slot(
                    "action-delete",
                    Button::new("action-delete")
                        .icon(IconName::Trash)
                        .label("Delete file")
                        .small()
                        .tooltip("Delete the selected file")
                        .disabled(!can_delete)
                        .bg(soft_danger)
                        .text_color(danger_text)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(id) = this.model.downloads.selected_id() {
                                this.open_delete_confirm(id, window, cx);
                            }
                        })),
                )),
        )
}

/// The section heading and the local collection controls below the toolbar.
pub(super) fn section_header(model: &AppModel, cx: &mut Context<RootView>) -> impl IntoElement {
    let heading = match model.downloads.filter.tab() {
        Tab::Downloading => "Downloading",
        Tab::Completed => "Completed",
        Tab::All | Tab::Queues => "All downloads",
    };
    let subtitle = format!(
        "{} downloads · {} active",
        model.visible_count(),
        model.visible_active_count()
    );
    let status = model.downloads.filter.status();
    let file_type = model.downloads.filter.file_type();
    let sort = model.downloads.sort();
    let border = cx.theme().border;
    let muted_foreground = cx.theme().muted_foreground;
    let view = cx.entity().downgrade();
    let filter_view = view.clone();
    let sort_view = view;

    div()
        .id("section-header")
        .debug_selector(|| "section-header".to_string())
        .flex()
        .items_end()
        .justify_between()
        .gap_4()
        .px_6()
        .pt_4()
        .pb_3()
        .flex_shrink_0()
        .border_b_1()
        .border_color(border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(
                    Label::new(heading)
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                )
                .child(
                    div()
                        .id("section-subtitle")
                        .debug_selector(|| "section-subtitle".to_string())
                        .role(Role::Label)
                        .aria_label(subtitle.clone())
                        .child(Label::new(subtitle).text_sm().text_color(muted_foreground))
                        .test_support(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(toolbar_slot(
                    "action-filter",
                    Button::new("action-filter")
                        .outline()
                        .small()
                        .icon(IconName::SlidersHorizontal)
                        .label(filter_button_label(status, file_type))
                        .tooltip("Filter downloads by status or file type")
                        .dropdown_menu(move |menu, _, _| {
                            build_filter_menu(menu, filter_view.clone(), status, file_type)
                        }),
                ))
                .child(toolbar_slot(
                    "action-sort",
                    Button::new("action-sort")
                        .ghost()
                        .small()
                        .icon(IconName::ArrowDownWideNarrow)
                        .label(sort_button_label(sort))
                        .tooltip("Sort downloads")
                        .dropdown_menu(move |menu, _, _| {
                            build_sort_menu(menu, sort_view.clone(), sort)
                        }),
                )),
        )
}

fn filter_button_label(status: StatusFilter, file_type: FileTypeFilter) -> String {
    match (status, file_type) {
        (StatusFilter::All, FileTypeFilter::AllTypes) => "Filter".to_string(),
        (StatusFilter::All, file_type) => format!("Filter · {}", file_type.short_label()),
        (status, FileTypeFilter::AllTypes) => format!("Filter · {}", status.label()),
        _ => "Filter · 2 active".to_string(),
    }
}

fn sort_button_label(sort: DownloadSort) -> String {
    sort.button_label()
        .map(|label| format!("Sort: {label}"))
        .unwrap_or_else(|| "Sort".to_string())
}

#[derive(Clone, Copy)]
enum FilterChoice {
    Status(StatusFilter),
    FileType(FileTypeFilter),
    Reset,
}

fn build_filter_menu(
    mut menu: PopupMenu,
    view: WeakEntity<RootView>,
    status: StatusFilter,
    file_type: FileTypeFilter,
) -> PopupMenu {
    let is_default = status == StatusFilter::All && file_type == FileTypeFilter::AllTypes;
    menu = menu
        .accessibility_label("Filter downloads")
        .item(filter_menu_item(
            "All",
            is_default,
            FilterChoice::Reset,
            view.clone(),
        ))
        .separator()
        .item(PopupMenuItem::label("By status"));
    for option in StatusFilter::ALL.into_iter().skip(1) {
        menu = menu.item(filter_menu_item(
            option.label(),
            option == status,
            FilterChoice::Status(option),
            view.clone(),
        ));
    }
    menu = menu.separator().item(PopupMenuItem::label("By file type"));
    for option in FileTypeFilter::ALL {
        menu = menu.item(filter_menu_item(
            option.label(),
            option == file_type,
            FilterChoice::FileType(option),
            view.clone(),
        ));
    }
    if !is_default {
        menu = menu.separator().item(filter_menu_item(
            "Reset filters",
            false,
            FilterChoice::Reset,
            view,
        ));
    }
    menu
}

fn filter_menu_item(
    label: &'static str,
    checked: bool,
    choice: FilterChoice,
    view: WeakEntity<RootView>,
) -> PopupMenuItem {
    PopupMenuItem::new(label)
        .checked(checked)
        .on_click(move |_, _, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |this, cx| match choice {
                    FilterChoice::Status(status) => this.set_status_filter(status, cx),
                    FilterChoice::FileType(file_type) => this.set_file_type_filter(file_type, cx),
                    FilterChoice::Reset => this.reset_download_filters(cx),
                });
            }
        })
}

fn build_sort_menu(
    mut menu: PopupMenu,
    view: WeakEntity<RootView>,
    current: DownloadSort,
) -> PopupMenu {
    menu = menu.accessibility_label("Sort downloads");
    for sort in DownloadSort::ALL {
        let item_view = view.clone();
        menu = menu.item(
            PopupMenuItem::new(sort.label())
                .checked(sort == current)
                .on_click(move |_, _, cx| {
                    if let Some(view) = item_view.upgrade() {
                        view.update(cx, |this, cx| this.set_sort(sort, cx));
                    }
                }),
        );
    }
    menu
}

/// Wrap a toolbar button so the existing `action-*` debug selectors keep
/// pointing at the same hit target the tests click.
fn toolbar_slot(id: &'static str, button: impl IntoElement) -> impl IntoElement {
    div()
        .id((id, 0u32))
        .debug_selector(move || id.to_string())
        .child(button)
}

/// Focus the search input, preserving the same focus path as Ctrl/Cmd+F.
pub(crate) fn focus_search_input(
    search_input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<RootView>,
) {
    search_input.update(cx, |state, cx| state.focus(window, cx));
}

#[cfg(test)]
mod tests {
    use crate::model::MAX_SEARCH_CHARS;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{ClipboardItem, Modifiers, TestAppContext};

    fn draw(cx: &mut gpui_kit::VisualTestContext) {
        cx.update(|window, cx| window.render_frame(cx));
    }

    fn click_menu_item(cx: &mut gpui_kit::VisualTestContext, label: &str) {
        let at = cx.update(|window, _| {
            window
                .within("popup-menu")
                .find_by_label(label)
                .bounds()
                .center()
        });
        cx.simulate_click(at, Modifiers::none());
        draw(cx);
    }

    fn click_sidebar_item(cx: &mut gpui_kit::VisualTestContext, label: &str) {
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

    fn assert_subtitle(cx: &mut gpui_kit::VisualTestContext, expected: &str) {
        assert_eq!(
            cx.update(|window, _| { window.find("section-subtitle").label().map(str::to_string) }),
            Some(expected.to_string())
        );
    }

    #[gpui_kit::test]
    fn sidebar_settings_opens_editable_settings(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);
        click_sidebar_item(cx, "Settings");
        assert!(view.read_with(cx, |view, _| view.settings_open));
        assert!(cx.debug_bounds("settings-save").is_some());
    }

    #[gpui_kit::test]
    fn toolbar_actions_follow_the_selected_row(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        let row = cx.debug_bounds("download-1").expect("completed row");
        cx.simulate_click(row.center(), Modifiers::none());
        draw(cx);
        cx.update(|window, cx| window.click("action-delete", cx));
        draw(cx);
        assert!(view.read_with(cx, |view, _| {
            view.model
                .downloads
                .dialogs
                .is_open(crate::model::Dialog::DeleteConfirm)
        }));

        cx.simulate_keystrokes("escape");
        draw(cx);
        let row = cx.debug_bounds("download-2").expect("active row");
        cx.simulate_click(row.center(), Modifiers::none());
        draw(cx);
        cx.update(|window, cx| window.click("action-pause", cx));
        draw(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view
                .model
                .downloads
                .row(2)
                .expect("row")
                .status
                .clone()),
            crate::model::Status::Paused
        );
    }

    #[gpui_kit::test]
    fn topbar_keeps_only_download_actions(cx: &mut TestAppContext) {
        let (_view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        for selector in ["action-add", "action-pause", "action-delete"] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        assert!(cx.update(|window, _| window.try_find("action-settings").is_none()));
        assert!(cx.update(|window, _| window.try_find("theme-toggle").is_none()));
        let topbar = cx.debug_bounds("topbar").expect("topbar is rendered");
        let delete = cx
            .debug_bounds("action-delete")
            .expect("delete action is rendered");
        assert!(delete.right() <= topbar.right());
    }

    #[gpui_kit::test]
    fn status_filter_menu_updates_rows_counts_and_reset(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        cx.update(|window, cx| window.click("action-filter", cx));
        draw(cx);
        click_menu_item(cx, "Paused");

        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.filter.status()),
            crate::model::StatusFilter::Paused
        );
        assert_eq!(
            view.read_with(cx, |view, _| {
                view.model
                    .visible_downloads()
                    .iter()
                    .map(|row| row.id)
                    .collect::<Vec<_>>()
            }),
            vec![3, 9]
        );
        assert!(cx.update(|window, _| window.try_find_by_label("Filter · Paused").is_some()));
        assert_subtitle(cx, "2 downloads · 0 active");

        cx.update(|window, cx| window.click("action-filter", cx));
        draw(cx);
        click_menu_item(cx, "Reset filters");
        assert_eq!(view.read_with(cx, |view, _| view.model.visible_count()), 10);
        assert!(!view.read_with(cx, |view, _| {
            view.model.downloads.filter.has_refinements()
        }));
    }

    #[gpui_kit::test]
    fn type_filter_composes_with_search_and_sidebar(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        cx.update(|window, cx| window.click("action-filter", cx));
        draw(cx);
        click_menu_item(cx, "Videos");
        assert_eq!(
            view.read_with(cx, |view, _| {
                view.model
                    .visible_downloads()
                    .iter()
                    .map(|row| row.id)
                    .collect::<Vec<_>>()
            }),
            vec![2, 9]
        );

        cx.update(|window, cx| window.click("search", cx));
        cx.update(|window, cx| window.input("documentary", cx));
        draw(cx);
        assert_eq!(view.read_with(cx, |view, _| view.model.visible_count()), 1);
        assert_subtitle(cx, "1 downloads · 0 active");

        click_sidebar_item(cx, "Completed");
        assert_eq!(view.read_with(cx, |view, _| view.model.visible_count()), 0);
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.filter.file_type()),
            crate::model::FileTypeFilter::Videos
        );
        assert_subtitle(cx, "0 downloads · 0 active");
    }

    #[gpui_kit::test]
    fn sort_menu_applies_named_size_and_default_orders(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        cx.update(|window, cx| window.click("action-sort", cx));
        draw(cx);
        click_menu_item(cx, "Name (A → Z)");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.sort()),
            crate::model::DownloadSort::NameAscending
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.model.visible_downloads()[0].id),
            7
        );
        assert!(cx.update(|window, _| window.try_find_by_label("Sort: Name A–Z").is_some()));

        cx.update(|window, cx| window.click("action-sort", cx));
        draw(cx);
        click_menu_item(cx, "Size (Largest first)");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.visible_downloads()[0].id),
            9
        );

        cx.update(|window, cx| window.click("action-sort", cx));
        draw(cx);
        click_menu_item(cx, "Newest first (default)");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.visible_downloads()[0].id),
            1
        );
    }

    #[gpui_kit::test]
    fn search_input_filters_clears_and_pastes(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        cx.update(|window, cx| window.click("search", cx));
        cx.update(|window, cx| window.input("report", cx));
        assert_eq!(
            view.read_with(cx, |view, _| view
                .model
                .downloads
                .filter
                .search()
                .to_string()),
            "report"
        );

        cx.update(|window, cx| window.press("escape", cx));
        assert_eq!(
            view.read_with(cx, |view, _| view
                .model
                .downloads
                .filter
                .search()
                .to_string()),
            ""
        );

        cx.write_to_clipboard(ClipboardItem::new_string("clipboard search".to_string()));
        cx.update(|window, cx| window.press("ctrl-v", cx));
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |view, _| view
                .model
                .downloads
                .filter
                .search()
                .to_string()),
            "clipboard search"
        );
    }

    #[gpui_kit::test]
    fn search_input_caps_at_the_model_limit(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);
        cx.update(|window, cx| window.click("search", cx));

        let long = "x".repeat(MAX_SEARCH_CHARS + 40);
        cx.update(|window, cx| window.input(&long, cx));

        assert_eq!(
            view.read_with(cx, |view, _| view
                .model
                .downloads
                .filter
                .search()
                .chars()
                .count()),
            MAX_SEARCH_CHARS
        );
        let value = cx.update(|window, _| {
            window
                .find("search")
                .value()
                .unwrap_or_default()
                .to_string()
        });
        assert_eq!(value.chars().count(), MAX_SEARCH_CHARS);
    }

    #[gpui_kit::test]
    fn shortcuts_open_add_and_focus_search(cx: &mut TestAppContext) {
        let (view, cx) = crate::ui::add_root_window(cx);
        draw(cx);

        cx.update(|window, cx| window.click("search", cx));
        // Move focus away from the field, then prove the shortcut brings it
        // back.
        cx.update(|window, cx| window.press("tab", cx));
        cx.update(|window, cx| window.press("ctrl-f", cx));
        assert_eq!(
            cx.update(|window, _| window.find("search").focused()),
            Some(true)
        );

        cx.update(|window, cx| window.press("ctrl-n", cx));
        draw(cx);
        assert!(view.read_with(cx, |view, _| {
            view.model
                .downloads
                .dialogs
                .is_open(crate::model::Dialog::AddDownload)
        }));
    }
}
