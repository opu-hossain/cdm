use crate::model::{AppModel, DownloadRow, Status, format_bytes, format_eta};
use crate::theme::{Color, ThemePalette};
use gpui::{
    Context, Div, FontWeight, IntoElement, MouseButton, Stateful, div, prelude::*, px, relative,
};

use super::{RootView, color, colors};

/// The scrollable download list.
pub(super) fn table(model: &AppModel, cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    let selected = model.downloads.selected_id();
    let mut rows = Vec::new();
    for row in model.visible_downloads() {
        rows.push(row_view(row, selected == Some(row.id), cx));
    }
    let empty = rows.is_empty();

    div()
        .id("download-list")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .py(px(6.))
        .children(rows)
        .when(empty, |element| {
            element.child(empty_state(palette, model.connected))
        })
}

fn row_view(row: &DownloadRow, selected: bool, cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    let row_id = row.id;
    let (icon, icon_tone) = icon_for(row, palette);
    let name = row.filename().to_string();
    let meta = meta_line(row);
    let show_progress = matches!(row.status, Status::Active | Status::Paused);
    let progress = row.progress.clamp(0.0, 1.0);
    let paused = row.status == Status::Paused;

    div()
        .id(format!("download-{row_id}"))
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(16.))
        .py(px(10.))
        .mx(px(8.))
        .my(px(2.))
        .rounded(px(8.))
        .cursor_pointer()
        .debug_selector(move || format!("download-{row_id}"))
        .when(selected, |element| element.bg(color(palette.surface2)))
        .when(!selected, |element| {
            element.hover(|style| style.bg(color(palette.surface)))
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                this.open_row_menu(row_id, event.position, cx);
                cx.stop_propagation();
            }),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.model.downloads.select(Some(row_id));
            cx.notify();
        }))
        .child(
            div()
                .w(px(34.))
                .h(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(color(icon_tone))
                .text_color(color(palette.white))
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .child(icon),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(div().truncate().text_size(px(13.)).child(name))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(color(palette.muted))
                        .child(meta),
                )
                .when(show_progress, |element| {
                    element.child(progress_bar(progress, paused, palette))
                }),
        )
        .child(status_pill(row, palette))
        .child(more_button(palette, row_id, cx))
}

fn icon_for(row: &DownloadRow, palette: &ThemePalette) -> (&'static str, Color) {
    let extension = row
        .filename()
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_uppercase())
        .unwrap_or_default();
    match extension.as_str() {
        "ZIP" | "7Z" | "RAR" | "TAR" | "GZ" => ("ZIP", palette.status_purple),
        "PDF" | "DOC" | "DOCX" | "TXT" | "MD" => ("DOC", palette.status_blue),
        "MP4" | "MKV" | "AVI" | "MOV" => ("VID", palette.status_orange),
        "EXE" | "APPIMAGE" | "MSI" | "DEB" | "RPM" => ("EXE", palette.status_green),
        "PNG" | "JPG" | "JPEG" | "GIF" => ("IMG", palette.status_gold),
        "MP3" | "OGG" | "FLAC" | "WAV" => ("AUD", palette.green),
        _ => ("FILE", palette.muted),
    }
}

fn meta_line(row: &DownloadRow) -> String {
    match &row.status {
        Status::Active => format!(
            "{} / {} · {}/s · ETA {}",
            format_bytes(row.bytes_received),
            format_bytes(row.total_bytes),
            format_bytes(row.speed_bps),
            format_eta(row.eta_seconds)
        ),
        Status::Paused => format!(
            "{} / {} · paused",
            format_bytes(row.bytes_received),
            format_bytes(row.total_bytes)
        ),
        Status::Done => "Completed".to_string(),
        Status::Error => {
            if row.error.is_empty() {
                "Error".to_string()
            } else {
                row.error.clone()
            }
        }
        Status::Queued => "Queued".to_string(),
        Status::Canceled => "Canceled".to_string(),
        Status::Unknown(value) => value.clone(),
    }
}

fn progress_bar(progress: f32, idle: bool, palette: &ThemePalette) -> impl IntoElement {
    let fill = if idle { palette.border } else { palette.accent };
    div()
        .w(px(150.))
        .h(px(5.))
        .mt(px(2.))
        .rounded(px(3.))
        .bg(color(palette.bg))
        .overflow_hidden()
        .child(div().h_full().w(relative(progress)).bg(color(fill)))
}

fn status_pill(row: &DownloadRow, palette: &ThemePalette) -> impl IntoElement {
    let (label, tone) = match &row.status {
        Status::Active => ("ACTIVE", palette.accent),
        Status::Done => ("DONE", palette.status_done),
        Status::Paused => ("PAUSED", palette.amber),
        Status::Error => ("ERROR", palette.status_error),
        Status::Queued => ("QUEUED", palette.status_blue),
        Status::Canceled => ("CANCELED", palette.muted),
        Status::Unknown(value) => (value.as_str(), palette.muted),
    };
    div()
        .min_w(px(64.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(20.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_center()
        .bg(color(tone).opacity(0.18))
        .text_color(color(tone))
        .child(label.to_string())
}

fn more_button(palette: &ThemePalette, row_id: u32, cx: &mut Context<RootView>) -> Stateful<Div> {
    div()
        .id(format!("more-{row_id}"))
        .w(px(28.))
        .h(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_color(color(palette.muted))
        .cursor_pointer()
        .debug_selector(move || format!("more-{row_id}"))
        .hover(|style| {
            style
                .bg(color(palette.border))
                .text_color(color(palette.text))
        })
        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
            this.open_row_menu(row_id, event.position(), cx);
            cx.stop_propagation();
        }))
        .child("...")
}

fn empty_state(palette: &ThemePalette, connected: bool) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .py(px(64.))
        .text_color(color(palette.muted))
        .child(div().text_size(px(15.)).child(if connected {
            "No downloads match the current filters."
        } else {
            "Waiting for the CDM daemon to connect."
        }))
        .child(div().text_size(px(12.)).child(if connected {
            "Try clearing the search or choosing another category."
        } else {
            "The download list will appear when the daemon is available."
        }))
}
