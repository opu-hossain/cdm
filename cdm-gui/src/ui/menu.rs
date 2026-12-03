//! Row context menu: the port of `draw_menu()` from `src/gui/gui_nuklear.c`.
//!
//! The menu is opened by right-clicking a row or clicking its `...` button.
//! Every item maps onto the same daemon commands the C GUI sends, and on
//! "Open" / "Open folder" this module launches the desktop opener directly
//! (`xdg-open`), matching `platform_open_path()` on Linux.

use std::process::{Command, Stdio};

use crate::ipc::AddOptions;
use crate::model::{AppModel, DownloadRow, Status};
use gpui::{
    ClipboardItem, Context, Div, MouseButton, Pixels, Point, Stateful, Window, div, prelude::*, px,
};

use super::root::command_applies;
use super::{RootView, color, colors};

/// Menu box used for viewport clamping; the real height is content-driven.
const MENU_WIDTH: f32 = 180.0;
const MENU_ITEM_HEIGHT: f32 = 30.0;
const MENU_PADDING: f32 = 5.0;
const MENU_SEPARATOR_HEIGHT: f32 = 7.0;

/// The open row menu and the window position it was opened at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowMenu {
    pub row_id: u32,
    pub opened_at: Point<Pixels>,
    /// Rendered height, used to clamp and to test whether a click is inside.
    pub height: f32,
}

/// Actions offered by the menu, in C order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open,
    Pause,
    Resume,
    Redownload,
    OpenFolder,
    CopyUrl,
    Details,
    RefreshUrl,
    Cancel,
    Remove,
    DeleteFile,
}

struct Item {
    id: &'static str,
    label: &'static str,
    action: Action,
    enabled: bool,
}

/// Build the C menu's items for one row. Kept pure so the enable rules can be
/// asserted without a window.
fn menu_items(row: &DownloadRow) -> Vec<Item> {
    let done = row.status.is_done();
    let paused = row.status == Status::Paused;
    let active = row.status == Status::Active;
    let removable = !active;

    let mut items = Vec::with_capacity(9);
    if done {
        items.push(Item {
            id: "open",
            label: "Open",
            action: Action::Open,
            enabled: true,
        });
    } else if row.can_pause() {
        items.push(Item {
            id: "pause",
            label: "Pause",
            action: Action::Pause,
            enabled: true,
        });
    } else if paused {
        items.push(Item {
            id: "resume",
            label: "Resume",
            action: Action::Resume,
            enabled: true,
        });
    } else {
        items.push(Item {
            id: "redownload",
            label: "Re-download",
            action: Action::Redownload,
            enabled: true,
        });
    }
    items.push(Item {
        id: "open-folder",
        label: "Open folder",
        action: Action::OpenFolder,
        enabled: true,
    });
    if done {
        items.push(Item {
            id: "redownload-2",
            label: "Re-download",
            action: Action::Redownload,
            enabled: true,
        });
    } else {
        items.push(Item {
            id: "copy-url",
            label: "Copy URL",
            action: Action::CopyUrl,
            enabled: true,
        });
    }
    items.push(Item {
        id: "details",
        label: "Show details",
        action: Action::Details,
        enabled: true,
    });
    items.push(Item {
        id: "refresh-url",
        label: "Refresh URL",
        action: Action::RefreshUrl,
        enabled: !active,
    });
    if row.can_pause() || paused {
        items.push(Item {
            id: "cancel",
            label: "Cancel",
            action: Action::Cancel,
            enabled: true,
        });
    }
    items.push(Item {
        id: "remove",
        label: "Remove from list",
        action: Action::Remove,
        enabled: removable,
    });
    items.push(Item {
        id: "delete-file",
        label: "Delete file",
        action: Action::DeleteFile,
        enabled: removable,
    });
    items
}

pub(crate) fn contains_menu_point(
    menu: &RowMenu,
    viewport: gpui::Size<Pixels>,
    point: Point<Pixels>,
) -> bool {
    let (x, y) = menu_position(menu.opened_at, menu.height, viewport);
    let point_x: f32 = point.x.into();
    let point_y: f32 = point.y.into();
    point_x >= x && point_x <= x + MENU_WIDTH && point_y >= y && point_y <= y + menu.height
}

/// Exact height of the panel for `items`, including the optional separator and
/// the one-pixel border.
fn menu_height(items: &[Item]) -> f32 {
    let separator = if items.len() > 5 {
        MENU_SEPARATOR_HEIGHT
    } else {
        0.0
    };
    items.len() as f32 * MENU_ITEM_HEIGHT + separator + 2.0 * MENU_PADDING + 2.0
}

fn menu_position(
    opened_at: Point<Pixels>,
    height: f32,
    viewport: gpui::Size<Pixels>,
) -> (f32, f32) {
    let viewport_width: f32 = viewport.width.into();
    let viewport_height: f32 = viewport.height.into();
    let opened_x: f32 = opened_at.x.into();
    let opened_y: f32 = opened_at.y.into();
    let mut x = opened_x;
    let mut y = opened_y + 6.0;
    if x + MENU_WIDTH > viewport_width {
        x = viewport_width - MENU_WIDTH - 8.0;
    }
    if y + height > viewport_height {
        y = (opened_y - height - 6.0).max(8.0);
    }
    (x.max(8.0), y.max(8.0))
}

impl RootView {
    /// Select `row_id` and open its menu at `position` (window coordinates).
    pub(crate) fn open_row_menu(
        &mut self,
        row_id: u32,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.model.downloads.dialogs.active.is_some() {
            return;
        }
        self.model.downloads.select(Some(row_id));
        let height = self
            .model
            .downloads
            .row(row_id)
            .map(|row| menu_height(&menu_items(row)))
            .unwrap_or(0.0);
        self.menu = Some(RowMenu {
            row_id,
            opened_at: position,
            height,
        });
        cx.notify();
    }

    pub(crate) fn close_row_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn run_menu_action(
        &mut self,
        row_id: u32,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.details = None;
        let Some(row) = self.model.downloads.row(row_id).cloned() else {
            cx.notify();
            return;
        };
        match action {
            Action::Open => open_path(&row.dest_path, false),
            Action::OpenFolder => open_path(&row.dest_path, true),
            Action::CopyUrl => cx.write_to_clipboard(ClipboardItem::new_string(row.url.clone())),
            Action::Pause => self.pause_download(row_id),
            Action::Resume => self.resume_download(row_id),
            Action::Cancel => self.cancel_download(row_id),
            Action::Redownload => self.redownload(&row),
            Action::RefreshUrl => {
                let applied = command_applies(
                    self.daemon
                        .as_mut()
                        .map(|daemon| daemon.refresh_url(row_id)),
                );
                if applied {
                    self.model.downloads.sync_selection();
                }
            }
            Action::Details => {
                self.model.downloads.dialogs.open_details(row_id);
                self.load_details(row_id);
                window.focus(&self.dialog_focus.details, cx);
            }
            Action::Remove => {
                let removed = command_applies(
                    self.daemon
                        .as_mut()
                        .map(|daemon| daemon.remove(row_id, false)),
                );
                if removed {
                    self.model.downloads.remove_row(row_id);
                    self.model.downloads.sync_selection();
                }
            }
            Action::DeleteFile => {
                self.open_delete_confirm(row_id, cx);
                if self
                    .model
                    .downloads
                    .dialogs
                    .is_open(crate::model::Dialog::DeleteConfirm)
                {
                    window.focus(&self.dialog_focus.delete_confirm, cx);
                }
            }
        }
        cx.notify();
    }

    /// Queue the row's URL again with the same destination path.
    fn redownload(&mut self, row: &DownloadRow) {
        let url = row.url.clone();
        let dest_path = row.dest_path.clone();
        let outcome = self
            .daemon
            .as_mut()
            .map(|daemon| daemon.add_download(&url, &dest_path, &AddOptions::default(), false));
        match outcome {
            Some(Ok(outcome)) if outcome.result.is_ok() && outcome.id != 0 => {
                self.model
                    .downloads
                    .add_local_row(outcome.id, url, dest_path);
            }
            None if !self.live => {
                let id = self.next_local_id();
                self.model.downloads.add_local_row(id, url, dest_path);
            }
            _ => {}
        }
    }
}

/// Render the backdrop and menu, if one is open.
pub(super) fn row_menu(
    model: &AppModel,
    menu: Option<&RowMenu>,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    let menu = menu?;
    let row = model.downloads.row(menu.row_id)?;
    let items = menu_items(row);
    let palette = colors();

    let viewport = window.viewport_size();
    let (x, y) = menu_position(menu.opened_at, menu.height, viewport);

    let mut list = div().flex().flex_col();
    for (index, item) in items.iter().enumerate() {
        if index == 5 {
            list = list.child(menu_separator(palette));
        }
        list = list.child(menu_item(item, menu.row_id, cx));
    }

    let panel = div()
        .id("row-menu")
        .absolute()
        .left(px(x))
        .top(px(y))
        .min_w(px(MENU_WIDTH))
        .flex()
        .flex_col()
        .p(px(5.))
        .rounded(px(8.))
        .bg(color(palette.surface2))
        .border_1()
        .border_color(color(palette.border))
        .child(list)
        .debug_selector(|| "row-menu".to_string());

    let layer = div()
        .id("row-menu-layer")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                let inside = this.menu.as_ref().is_some_and(|menu| {
                    contains_menu_point(menu, window.viewport_size(), event.position)
                });
                if !inside {
                    this.close_row_menu(cx);
                    cx.stop_propagation();
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                let inside = this.menu.as_ref().is_some_and(|menu| {
                    contains_menu_point(menu, window.viewport_size(), event.position)
                });
                if !inside {
                    this.close_row_menu(cx);
                    cx.stop_propagation();
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                let inside = this.menu.as_ref().is_some_and(|menu| {
                    contains_menu_point(menu, window.viewport_size(), event.position)
                });
                if !inside {
                    this.close_row_menu(cx);
                    cx.stop_propagation();
                }
            }),
        )
        .child(panel);

    Some(layer)
}

fn menu_item(item: &Item, row_id: u32, cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    let enabled = item.enabled;
    let label = item.label;
    let foreground = if enabled {
        palette.text
    } else {
        palette.disabled
    };
    let action = item.action;
    let selector = item.id;
    let element_id = format!("row-menu-item-{selector}");

    div()
        .id(element_id)
        .h(px(MENU_ITEM_HEIGHT))
        .flex()
        .items_center()
        .px(px(8.))
        .rounded(px(4.))
        .text_size(px(12.))
        .text_color(color(foreground))
        .debug_selector(move || format!("row-menu-{selector}"))
        .when(enabled, |element| {
            element.cursor_pointer().hover(|style| {
                style
                    .bg(color(palette.accent_dim))
                    .text_color(color(palette.white))
            })
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            if enabled {
                this.run_menu_action(row_id, action, window, cx);
            }
        }))
        .child(label)
}

fn menu_separator(palette: &crate::theme::ThemePalette) -> Div {
    div()
        .h(px(7.))
        .mx(px(2.))
        .py(px(3.))
        .child(div().h(px(1.)).w_full().bg(color(palette.border)))
}

/// Launch the desktop opener on `path`, or on its parent when `folder`.
fn open_path(path: &str, folder: bool) {
    let target = if folder {
        match parent_dir(path) {
            Some(parent) => parent,
            None => return,
        }
    } else {
        path
    };
    if target.is_empty() {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Destination folder of an absolute path. Relative paths have no folder to
/// open, matching the C UI's rejection of a missing separator.
fn parent_dir(path: &str) -> Option<&str> {
    match path.rsplit_once('/') {
        Some(("", _)) => Some("/"),
        Some((parent, _)) if !parent.is_empty() => Some(parent),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext};

    fn draw(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not rendered"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    #[gpui::test]
    fn more_button_opens_the_menu_and_copy_url_uses_the_clipboard(cx: &mut TestAppContext) {
        let (view, mut cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        draw(&mut cx);
        let url = view.read_with(cx, |view, _| {
            view.model.downloads.row(2).expect("mock row").url.clone()
        });

        click(&mut cx, "more-2");
        draw(&mut cx);
        assert!(
            cx.debug_bounds("row-menu").is_some(),
            "the menu should open from the row button"
        );

        click(&mut cx, "row-menu-copy-url");
        draw(&mut cx);
        assert!(
            cx.debug_bounds("row-menu").is_none(),
            "choosing an item should close the menu"
        );
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some(url.as_str())
        );
    }

    #[gpui::test]
    fn escape_closes_details_and_delete_dialogs(cx: &mut TestAppContext) {
        use crate::model::Dialog;

        let (view, mut cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        draw(&mut cx);

        let more = cx.debug_bounds("more-2").expect("more button is rendered");
        cx.simulate_click(more.center(), Modifiers::none());
        draw(&mut cx);
        let details = cx
            .debug_bounds("row-menu-details")
            .expect("details action is rendered");
        cx.simulate_click(details.center(), Modifiers::none());
        draw(&mut cx);
        assert!(view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.is_open(Dialog::Details)
        }));

        cx.simulate_keystrokes("escape");
        draw(&mut cx);
        assert!(!view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.is_open(Dialog::Details)
        }));

        let more = cx.debug_bounds("more-1").expect("more button is rendered");
        cx.simulate_click(more.center(), Modifiers::none());
        draw(&mut cx);
        let delete = cx
            .debug_bounds("row-menu-delete-file")
            .expect("delete action is rendered");
        cx.simulate_click(delete.center(), Modifiers::none());
        draw(&mut cx);
        assert!(view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.is_open(Dialog::DeleteConfirm)
        }));

        cx.simulate_keystrokes("escape");
        draw(&mut cx);
        assert!(!view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.is_open(Dialog::DeleteConfirm)
        }));
    }

    #[gpui::test]
    fn right_click_opens_the_menu_and_the_backdrop_closes_it(cx: &mut TestAppContext) {
        let (view, mut cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        draw(&mut cx);
        let row_bounds = cx.debug_bounds("download-2").expect("row is rendered");
        cx.simulate_mouse_down(row_bounds.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row_bounds.center(), MouseButton::Right, Modifiers::none());
        draw(&mut cx);
        assert!(cx.debug_bounds("row-menu").is_some());
        view.read_with(cx, |view, _| {
            assert_eq!(view.model.downloads.selected_id(), Some(2));
        });

        cx.simulate_click(gpui::point(px(2.), px(2.)), Modifiers::none());
        draw(&mut cx);
        assert!(cx.debug_bounds("row-menu").is_none());
    }

    fn row(status: Status) -> DownloadRow {
        DownloadRow::new(7, 0, "https://example.com/a.zip", "/tmp/a.zip", status, 0.0)
    }

    fn labels(items: &[Item]) -> Vec<&'static str> {
        items.iter().map(|item| item.label).collect()
    }

    #[test]
    fn done_rows_offer_open_and_redownload() {
        let items = menu_items(&row(Status::Done));
        assert_eq!(
            labels(&items),
            [
                "Open",
                "Open folder",
                "Re-download",
                "Show details",
                "Refresh URL",
                "Remove from list",
                "Delete file",
            ]
        );
    }

    #[test]
    fn active_rows_pause_and_cannot_be_removed() {
        let items = menu_items(&row(Status::Active));
        assert_eq!(items[0].label, "Pause");
        assert_eq!(items[1].label, "Open folder");
        assert_eq!(items[2].label, "Copy URL");
        assert!(!items[4].enabled, "refresh URL is disabled while active");
        assert_eq!(items[5].label, "Cancel");
        assert!(!items[6].enabled, "remove is disabled while active");
        assert!(!items[7].enabled, "delete is disabled while active");
    }

    #[test]
    fn paused_rows_resume_and_cancel() {
        let items = menu_items(&row(Status::Paused));
        assert_eq!(items[0].label, "Resume");
        assert_eq!(items[5].label, "Cancel");
        assert!(items[6].enabled);
        assert!(items[7].enabled);
    }

    #[test]
    fn error_rows_can_redownload() {
        let items = menu_items(&row(Status::Error));
        assert_eq!(items[0].label, "Re-download");
        assert_eq!(items[2].label, "Copy URL");
        assert!(!items.iter().any(|item| item.label == "Cancel"));
    }

    #[test]
    fn open_folder_uses_the_parent_directory() {
        assert_eq!(parent_dir("/tmp/a.zip"), Some("/tmp"));
        assert_eq!(parent_dir("/a.zip"), Some("/"));
        assert_eq!(parent_dir("a.zip"), None);
    }

    #[gpui::test]
    fn right_click_and_more_button_open_the_row_menu(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton};

        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let row = cx
            .debug_bounds("download-1")
            .expect("first row is rendered");
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.menu.map(|menu| menu.row_id)),
            Some(1)
        );

        view.update_in(cx, |view, _, cx| view.close_row_menu(cx));

        let more = cx
            .debug_bounds("more-2")
            .expect("second row more button is rendered");
        cx.simulate_click(more.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.menu.map(|menu| menu.row_id)),
            Some(2)
        );
    }

    #[gpui::test]
    fn row_menu_item_dispatches_and_outside_click_dismisses(cx: &mut gpui::TestAppContext) {
        use crate::model::Dialog;
        use gpui::{Modifiers, MouseButton};

        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let more = cx.debug_bounds("more-1").expect("more button is rendered");
        cx.simulate_click(more.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let details = cx
            .debug_bounds("row-menu-details")
            .expect("details action is rendered");
        cx.simulate_mouse_down(details.center(), MouseButton::Left, Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(view.read_with(cx, |view, _| view.menu.is_some()));
        cx.simulate_mouse_up(details.center(), MouseButton::Left, Modifiers::none());
        view.read_with(cx, |view, _| {
            assert!(view.menu.is_none());
            assert!(view.model.downloads.dialogs.is_open(Dialog::Details));
        });

        view.update_in(cx, |view, _, cx| {
            view.model.downloads.dialogs.close();
            view.open_row_menu(1, gpui::point(gpui::px(100.), gpui::px(100.)), cx);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let outside = cx
            .debug_bounds("action-add")
            .expect("add action is rendered");
        cx.simulate_mouse_down(outside.center(), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(outside.center(), MouseButton::Left, Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(view.read_with(cx, |view, _| view.menu.is_none()));
    }
}
