use crate::model::{AppModel, MAX_SEARCH_CHARS, Status, Tab};
use crate::theme::ThemePalette;
use gpui::{
    Context, Div, FocusHandle, FontWeight, IntoElement, KeyDownEvent, Stateful, Window, div,
    prelude::*, px,
};

use super::RootView;
use super::color;
use super::colors;
use super::dialogs::text_content;
use super::editing::{EditResult, EditState, TextTarget};

/// Brand, status tabs, search field, and connection indicator.
pub(super) fn topbar(
    model: &AppModel,
    search_focus: &FocusHandle,
    edit: &EditState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Div {
    let palette = colors();
    let active = model.downloads.filter.tab();

    let mut tabs = Vec::new();
    for (tab, label) in [
        (Tab::All, "All"),
        (Tab::Downloading, "Downloading"),
        (Tab::Completed, "Completed"),
    ] {
        tabs.push(tab_button(tab, label, active == tab, cx));
    }

    div()
        .flex()
        .items_center()
        .gap(px(24.))
        .px(px(18.))
        .h(px(52.))
        .flex_shrink_0()
        .bg(color(palette.surface))
        .border_b_1()
        .border_color(color(palette.border))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(15.))
                .child("CDM"),
        )
        .child(div().flex().gap(px(4.)).children(tabs))
        .child(search_box(model, search_focus, edit, window, cx))
        .child(connection_status(model, palette))
}

fn tab_button(
    tab: Tab,
    label: &'static str,
    active: bool,
    cx: &mut Context<RootView>,
) -> Stateful<Div> {
    let palette = colors();
    div()
        .id(format!("tab-{label}"))
        .px(px(14.))
        .py(px(8.))
        .rounded(px(7.))
        .text_size(px(13.))
        .cursor_pointer()
        .when(active, |element| {
            element
                .bg(color(palette.surface2))
                .text_color(color(palette.text))
        })
        .when(!active, |element| {
            element
                .text_color(color(palette.muted))
                .hover(|style| style.text_color(color(palette.text)))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.model.downloads.filter.set_tab(tab);
            this.model.downloads.sync_selection();
            cx.notify();
        }))
        .child(label)
}

fn search_box(
    model: &AppModel,
    focus: &FocusHandle,
    edit: &EditState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Stateful<Div> {
    let palette = colors();
    let query = model.downloads.filter.search().to_string();
    let has_query = !query.is_empty();
    let focused = focus.is_focused(window);
    let cursor = focused
        .then(|| edit.cursor_for(TextTarget::Search))
        .flatten();
    let focus_handle = focus.clone();

    div()
        .id("search")
        .flex_1()
        .max_w(px(340.))
        .ml_auto()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .h(px(32.))
        .rounded(px(7.))
        .bg(color(palette.bg))
        .border_1()
        .border_color(if focused {
            color(palette.accent)
        } else {
            color(palette.border)
        })
        .overflow_hidden()
        .cursor_text()
        .track_focus(focus)
        .relative()
        .debug_selector(|| "search".to_string())
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                let query = this.model.downloads.filter.search().to_string();
                window.focus(&focus_handle, cx);
                this.place_text_cursor(TextTarget::Search, &query, event.position.x, window);
                cx.notify();
            }),
        )
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                this.model.downloads.filter.clear_search();
                this.begin_text_edit(TextTarget::Search, "");
                this.model.downloads.sync_selection();
                cx.notify();
                return;
            }
            let current = this.model.downloads.filter.search().to_string();
            if let EditResult::Changed(query) =
                this.edit_text(TextTarget::Search, &current, MAX_SEARCH_CHARS, event, cx)
            {
                this.model.downloads.filter.set_search(&query);
            }
            this.model.downloads.sync_selection();
            cx.notify();
        }))
        .child(text_content(
            &query,
            "Search downloads…",
            cursor,
            has_query,
            palette,
        ))
        .child(super::editing::input_handler_canvas(
            TextTarget::Search,
            focus,
            cx.entity(),
        ))
        .when(has_query, |element| {
            element.child(
                div()
                    .id("clear-search")
                    .px(px(4.))
                    .cursor_pointer()
                    .text_color(color(palette.muted))
                    .hover(|style| style.text_color(color(palette.text)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.downloads.filter.clear_search();
                        this.begin_text_edit(TextTarget::Search, "");
                        this.model.downloads.sync_selection();
                        cx.notify();
                    }))
                    .child("×"),
            )
        })
}

fn connection_status(model: &AppModel, palette: &ThemePalette) -> impl IntoElement {
    let (label, tone) = if model.connected {
        ("Connected", palette.green)
    } else {
        ("Disconnected", palette.red)
    };
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(13.))
        .text_color(color(tone))
        .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(color(tone)))
        .child(label)
}

/// The slim action strip above the download table.
pub(super) fn actionbar(model: &AppModel, cx: &mut Context<RootView>) -> Div {
    let palette = colors();
    let selected = model.selected_row();
    let can_pause = selected.map(|row| row.can_pause()).unwrap_or(false);
    let can_resume = selected
        .map(|row| row.status == Status::Paused)
        .unwrap_or(false);
    let can_cancel = can_pause || can_resume;

    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(16.))
        .py(px(8.))
        .flex_shrink_0()
        .border_b_1()
        .border_color(color(palette.border))
        .child(add_download_button(cx))
        .child(action_button("Cancel", can_cancel, cx, |this| {
            if let Some(id) = this.model.downloads.selected_id() {
                this.cancel_download(id);
            }
        }))
        .child(separator(palette))
        .child(action_button("Pause", can_pause, cx, |this| {
            if let Some(id) = this.model.downloads.selected_id() {
                this.pause_download(id);
            }
        }))
        .child(action_button("Resume", can_resume, cx, |this| {
            if let Some(id) = this.model.downloads.selected_id() {
                this.resume_download(id);
            }
        }))
        .child(separator(palette))
        .child(settings_action_button(cx))
        .child(diagnostics_action_button(cx))
        .child(
            div()
                .ml_auto()
                .text_size(px(12.))
                .text_color(color(palette.muted))
                .child(format!("{} downloads", model.visible_count())),
        )
}

fn add_download_button(cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    div()
        .id("action-add")
        .px(px(10.))
        .min_w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(color(palette.muted))
        .cursor_pointer()
        .debug_selector(|| "action-add".to_string())
        .hover(|style| {
            style
                .bg(color(palette.surface2))
                .text_color(color(palette.text))
        })
        .on_click(cx.listener(|this, _, window, cx| {
            this.open_add_download(window, cx);
        }))
        .child("Add")
}

fn settings_action_button(cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    div()
        .id("action-settings")
        .px(px(10.))
        .min_w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(color(palette.muted))
        .cursor_pointer()
        .debug_selector(|| "action-settings".to_string())
        .hover(|style| {
            style
                .bg(color(palette.surface2))
                .text_color(color(palette.text))
        })
        .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
        .child("Settings")
}

fn diagnostics_action_button(cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    div()
        .id("action-diagnostics")
        .px(px(10.))
        .min_w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(color(palette.muted))
        .cursor_pointer()
        .debug_selector(|| "action-diagnostics".to_string())
        .hover(|style| {
            style
                .bg(color(palette.surface2))
                .text_color(color(palette.text))
        })
        .on_click(cx.listener(|this, _, _, cx| this.copy_diagnostics(cx)))
        .child("Copy diagnostics")
}

fn action_button(
    label: &'static str,
    enabled: bool,
    cx: &mut Context<RootView>,
    action: impl Fn(&mut RootView) + 'static,
) -> Stateful<Div> {
    let palette = colors();
    let foreground = if enabled {
        palette.muted
    } else {
        palette.disabled
    };
    div()
        .id(format!("action-{label}"))
        .px(px(10.))
        .min_w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(color(foreground))
        .when(enabled, |element| {
            element.cursor_pointer().hover(|style| {
                style
                    .bg(color(palette.surface2))
                    .text_color(color(palette.text))
            })
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            if enabled {
                action(this);
                cx.notify();
            }
        }))
        .child(label)
}

fn separator(palette: &ThemePalette) -> impl IntoElement {
    div()
        .w(px(1.))
        .h(px(20.))
        .mx(px(6.))
        .bg(color(palette.border))
}

#[cfg(test)]
mod tests {
    use crate::ui::RootView;
    use gpui::{ClipboardItem, Modifiers, TestAppContext};

    #[gpui::test]
    fn settings_button_opens_editable_settings(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-settings")
            .expect("settings button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(view.read_with(cx, |view, _| view.settings_open));
        assert!(cx.debug_bounds("settings-save").is_some());
    }

    #[gpui::test]
    fn diagnostics_button_copies_support_text(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-diagnostics")
            .expect("diagnostics button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("diagnostics copied to the clipboard");
        assert!(text.contains("cdm-gui "));
        assert!(text.contains("daemon: "));
        assert!(text.contains("config version: "));
        let downloads = view.read_with(cx, |view, _| view.model.downloads.rows().len());
        assert!(text.contains(&format!("downloads: {downloads}")));
    }

    #[gpui::test]
    fn search_accepts_clipboard_paste(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let search = cx.debug_bounds("search").expect("search field is rendered");
        cx.simulate_click(search.center(), Modifiers::none());
        cx.write_to_clipboard(ClipboardItem::new_string("clipboard search".to_string()));
        cx.simulate_keystrokes("ctrl-v");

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
}
