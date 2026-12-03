use crate::model::{AppModel, Tab};
use crate::theme::ThemePalette;
use gpui::{Context, Div, FontWeight, IntoElement, Stateful, div, prelude::*, px, relative};

use super::{RootView, color, colors};

/// New-download action, category filters, status shortcuts, and storage usage.
pub(super) fn sidebar(model: &AppModel, cx: &mut Context<RootView>) -> Div {
    let palette = colors();

    let mut categories = Vec::new();
    categories.push(category_item(model, None, "A", "All categories", cx));
    for category in model.downloads.categories() {
        categories.push(category_item(
            model,
            Some(category.id),
            category_icon(category.id),
            &category.name,
            cx,
        ));
    }

    let mut statuses = Vec::new();
    for (tab, label, icon) in [
        (Tab::All, "All downloads", "A"),
        (Tab::Downloading, "Downloading", "D"),
        (Tab::Completed, "Completed", "C"),
    ] {
        statuses.push(status_item(model, tab, label, icon, cx));
    }

    div()
        .w(px(220.))
        .flex()
        .flex_col()
        .p(px(14.))
        .flex_shrink_0()
        .bg(color(palette.surface))
        .border_r_1()
        .border_color(color(palette.border))
        .child(new_download_button(palette, cx))
        .child(section_label("CATEGORIES", palette))
        .child(div().flex().flex_col().gap(px(2.)).children(categories))
        .child(section_label("STATUS", palette))
        .child(div().flex().flex_col().gap(px(2.)).children(statuses))
        .child(div().flex_1())
        .child(storage_footer(model, palette))
}

fn category_icon(id: u32) -> &'static str {
    match id {
        1 => "D",
        2 => "Z",
        3 => "M",
        4 => "V",
        5 => "P",
        _ => "•",
    }
}

fn new_download_button(palette: &ThemePalette, cx: &mut Context<RootView>) -> Stateful<Div> {
    div()
        .id("new-download")
        .w_full()
        .py(px(11.))
        .mb(px(16.))
        .rounded(px(8.))
        .bg(color(palette.accent))
        .text_color(color(palette.white))
        .text_center()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|style| style.bg(color(palette.accent_hover)))
        .on_click(cx.listener(|this, _, window, cx| {
            this.open_add_download(window, cx);
        }))
        .child("+ New Download")
}

fn section_label(text: &'static str, palette: &ThemePalette) -> impl IntoElement {
    div()
        .mt(px(16.))
        .mb(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(color(palette.muted))
        .child(text)
}

fn category_item(
    model: &AppModel,
    category: Option<u32>,
    icon: &'static str,
    label: &str,
    cx: &mut Context<RootView>,
) -> Stateful<Div> {
    let palette = colors();
    let active = model.downloads.filter.category() == category;
    let count = model.category_count(category);
    let id = match category {
        Some(id) => format!("category-{id}"),
        None => "category-all".to_string(),
    };

    filter_item(id, icon, label, count, active, palette).on_click(cx.listener(
        move |this, _, _, cx| {
            this.model.downloads.filter.set_category(category);
            this.model.downloads.sync_selection();
            cx.notify();
        },
    ))
}

fn status_item(
    model: &AppModel,
    tab: Tab,
    label: &'static str,
    icon: &'static str,
    cx: &mut Context<RootView>,
) -> Stateful<Div> {
    let palette = colors();
    let active = model.downloads.filter.tab() == tab;
    let count = model.tab_count(tab);
    let id = format!("status-{label}");

    filter_item(id, icon, label, count, active, palette).on_click(cx.listener(
        move |this, _, _, cx| {
            this.model.downloads.filter.set_tab(tab);
            this.model.downloads.sync_selection();
            cx.notify();
        },
    ))
}

fn filter_item(
    id: String,
    icon: &'static str,
    label: &str,
    count: usize,
    active: bool,
    palette: &ThemePalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(7.))
        .text_size(px(13.))
        .cursor_pointer()
        .when(active, |element| {
            element
                .bg(color(palette.accent_dim))
                .text_color(color(palette.white))
        })
        .when(!active, |element| {
            element.text_color(color(palette.muted)).hover(|style| {
                style
                    .bg(color(palette.surface2))
                    .text_color(color(palette.text))
            })
        })
        .child(
            div()
                .w(px(16.))
                .text_center()
                .text_size(px(11.))
                .child(icon),
        )
        .child(div().flex_1().truncate().child(label.to_string()))
        .child(div().text_size(px(11.)).child(count.to_string()))
}

fn storage_footer(model: &AppModel, palette: &ThemePalette) -> impl IntoElement {
    let known = !model.storage_free.is_empty();
    let fraction = (model.storage_used_percent / 100.0).clamp(0.0, 1.0);
    div()
        .pt(px(14.))
        .border_t_1()
        .border_color(color(palette.border))
        .child(
            div()
                .mb(px(6.))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(palette.muted))
                .child("LOCAL STORAGE"),
        )
        .child(
            div()
                .h(px(5.))
                .w_full()
                .mb(px(6.))
                .rounded(px(3.))
                .bg(color(palette.bg))
                .overflow_hidden()
                .when(known, |element| {
                    element.child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .bg(color(palette.accent)),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(color(palette.muted))
                .child(if known {
                    format!(
                        "{:.0}% used · {} free",
                        model.storage_used_percent, model.storage_free
                    )
                } else {
                    "Storage usage unavailable".to_string()
                }),
        )
}
