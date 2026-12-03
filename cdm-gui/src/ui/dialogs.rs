//! Add-download and browser-confirmation dialogs.
//!
//! These are ports of `draw_add()` and `draw_confirmation()` from the C UI:
//! the Add dialog validates an http(s) URL, exposes the advanced request
//! options, and resets its draft after a successful enqueue; the browser
//! dialog mirrors `docs/ui/browser-integration/confirm.html` and validates the
//! offer before confirming it.
//!
//! State lives in [`crate::model`] (`DialogState` / `AddDownloadDraft`). This
//! module only owns focus handles and transient error text on [`RootView`].

use crate::ipc::{AddOptions, DownloadDetails};
use crate::model::{AddDownloadDraft, AppModel, Dialog, format_bytes, is_http_url};
use crate::theme::ThemePalette;
use gpui::{
    Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Stateful, Window, div,
    prelude::*, px, relative,
};

use super::RootView;
use super::color;
use super::colors;
use super::editing::{CursorInfo, EditResult, EditState, TextTarget};

/// `IPC_BROWSER_HAS_COOKIE` / `HAS_USER_AGENT` / `HAS_REFERER`.
pub(crate) const BROWSER_HAS_COOKIE: u32 = 1;
pub(crate) const BROWSER_HAS_USER_AGENT: u32 = 2;
pub(crate) const BROWSER_HAS_REFERER: u32 = 4;

/// `IPC_BROWSER_MEDIA_*` values.
pub(crate) const BROWSER_MEDIA_HLS: u32 = 1;
pub(crate) const BROWSER_MEDIA_DASH: u32 = 2;
pub(crate) const BROWSER_MEDIA_VIDEO: u32 = 3;

/// Focus handles for every dialog input. Kept on [`RootView`] so the handles
/// survive between frames.
pub(crate) struct DialogFocus {
    pub add_url: FocusHandle,
    pub add_folder: FocusHandle,
    pub add_cookie: FocusHandle,
    pub add_referrer: FocusHandle,
    pub add_headers: FocusHandle,
    pub add_sha256: FocusHandle,
    pub add_speed: FocusHandle,
    pub browser_filename: FocusHandle,
    pub browser_folder: FocusHandle,
    pub settings_directory: FocusHandle,
    pub settings_proxy_url: FocusHandle,
    pub settings_proxy_user: FocusHandle,
    pub settings_proxy_password: FocusHandle,
    pub settings_user_agent: FocusHandle,
    pub settings_max_concurrent: FocusHandle,
    pub settings_retry_attempts: FocusHandle,
    pub settings_retry_base: FocusHandle,
    pub settings_retry_max: FocusHandle,
    pub settings_max_speed: FocusHandle,
    pub settings_max_connections: FocusHandle,
    pub settings_connect_timeout: FocusHandle,
    pub settings_transfer_timeout: FocusHandle,
    pub settings_update_interval: FocusHandle,
    pub settings_update_base_url: FocusHandle,
    pub settings_update_pinned_version: FocusHandle,
    pub details: FocusHandle,
    pub delete_confirm: FocusHandle,
}

impl DialogFocus {
    pub(crate) fn new(cx: &mut Context<RootView>) -> Self {
        Self {
            add_url: cx.focus_handle(),
            add_folder: cx.focus_handle(),
            add_cookie: cx.focus_handle(),
            add_referrer: cx.focus_handle(),
            add_headers: cx.focus_handle(),
            add_sha256: cx.focus_handle(),
            add_speed: cx.focus_handle(),
            browser_filename: cx.focus_handle(),
            browser_folder: cx.focus_handle(),
            settings_directory: cx.focus_handle(),
            settings_proxy_url: cx.focus_handle(),
            settings_proxy_user: cx.focus_handle(),
            settings_proxy_password: cx.focus_handle(),
            settings_user_agent: cx.focus_handle(),
            settings_max_concurrent: cx.focus_handle(),
            settings_retry_attempts: cx.focus_handle(),
            settings_retry_base: cx.focus_handle(),
            settings_retry_max: cx.focus_handle(),
            settings_max_speed: cx.focus_handle(),
            settings_max_connections: cx.focus_handle(),
            settings_connect_timeout: cx.focus_handle(),
            settings_transfer_timeout: cx.focus_handle(),
            settings_update_interval: cx.focus_handle(),
            settings_update_base_url: cx.focus_handle(),
            settings_update_pinned_version: cx.focus_handle(),
            details: cx.focus_handle(),
            delete_confirm: cx.focus_handle(),
        }
    }
}

/// Which Add-download text input received a key event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddField {
    Url,
    Folder,
    Cookie,
    Referrer,
    Headers,
    Sha256,
    SpeedLimit,
}

impl AddField {
    fn capacity(self) -> usize {
        self.target().capacity()
    }

    fn value_mut(self, draft: &mut AddDownloadDraft) -> &mut String {
        match self {
            AddField::Url => &mut draft.url,
            AddField::Folder => &mut draft.folder,
            AddField::Cookie => &mut draft.cookie,
            AddField::Referrer => &mut draft.referrer,
            AddField::Headers => &mut draft.headers,
            AddField::Sha256 => &mut draft.sha256,
            AddField::SpeedLimit => &mut draft.speed_limit_text,
        }
    }

    fn target(self) -> TextTarget {
        match self {
            AddField::Url => TextTarget::AddUrl,
            AddField::Folder => TextTarget::AddFolder,
            AddField::Cookie => TextTarget::AddCookie,
            AddField::Referrer => TextTarget::AddReferrer,
            AddField::Headers => TextTarget::AddHeaders,
            AddField::Sha256 => TextTarget::AddSha256,
            AddField::SpeedLimit => TextTarget::AddSpeed,
        }
    }
}

/// Which browser-confirmation text input received a key event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BrowserField {
    Filename,
    Folder,
}

impl BrowserField {
    fn capacity(self) -> usize {
        self.target().capacity()
    }

    fn target(self) -> TextTarget {
        match self {
            BrowserField::Filename => TextTarget::BrowserFilename,
            BrowserField::Folder => TextTarget::BrowserFolder,
        }
    }
}

/// A minimal stand-in for `IpcBrowserOffer`, enough to render the confirmation
/// popup before the IPC client is wired in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BrowserOffer {
    pub offer_id: u32,
    pub url: String,
    pub filename: String,
    pub total_bytes: u64,
    pub context_flags: u32,
    pub media_kind: u32,
}

/// Editable state for the browser confirmation popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BrowserConfirmState {
    pub offer: BrowserOffer,
    pub folder: String,
    pub error: Option<String>,
    pub duplicate: bool,
}

impl BrowserConfirmState {
    #[allow(dead_code)] // Used by the browser-popup entry point once offers are wired.
    pub(crate) fn new(offer: BrowserOffer, default_folder: impl Into<String>) -> Self {
        Self {
            offer,
            folder: default_folder.into(),
            error: None,
            duplicate: false,
        }
    }

    /// `filename_valid()` from `browser_popup.c`.
    pub(crate) fn filename_valid(&self) -> bool {
        filename_valid(&self.offer.filename)
    }

    /// Returns the joined destination path, or the error shown under the form.
    pub(crate) fn validate(&self) -> Result<String, &'static str> {
        if !is_http_url(&self.offer.url) {
            return Err("The download URL is not valid.");
        }
        if self.folder.is_empty() {
            return Err("Choose a destination folder.");
        }
        if !self.filename_valid() {
            return Err("Choose a valid filename.");
        }
        Ok(join_folder(&self.folder, &self.offer.filename))
    }
}

// ---------------------------------------------------------------------------
// Root view actions
// ---------------------------------------------------------------------------

impl RootView {
    /// Opens the Add-download modal and focuses the URL field.
    pub(crate) fn open_add_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_folder = self.model.default_folder.clone();
        let add = &mut self.model.downloads.dialogs.add;
        if add.folder.is_empty() {
            add.folder = default_folder;
        }
        self.model.downloads.dialogs.open(Dialog::AddDownload);
        self.dialog_error = None;
        let url = self.model.downloads.dialogs.add.url.clone();
        self.begin_text_edit(TextTarget::AddUrl, &url);
        window.focus(&self.dialog_focus.add_url, cx);
        cx.notify();
    }

    pub(crate) fn close_add_download(&mut self, cx: &mut Context<Self>) {
        self.model.downloads.dialogs.close();
        self.dialog_error = None;
        cx.notify();
    }

    pub(crate) fn toggle_add_advanced(&mut self, cx: &mut Context<Self>) {
        let add = &mut self.model.downloads.dialogs.add;
        add.advanced = !add.advanced;
        cx.notify();
    }

    /// Routes a key press into the active Add-download field.
    pub(crate) fn edit_add_field(
        &mut self,
        field: AddField,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" => {
                self.close_add_download(cx);
                return;
            }
            "enter" => {
                self.submit_add_download(cx);
                return;
            }
            _ => {}
        }
        let draft = &mut self.model.downloads.dialogs.add;
        let current = field.value_mut(draft).clone();
        if let EditResult::Changed(value) =
            self.edit_text(field.target(), &current, field.capacity(), event, cx)
        {
            *field.value_mut(&mut self.model.downloads.dialogs.add) = value;
            if field == AddField::Folder {
                self.model.downloads.dialogs.add.folder_explicit = true;
            }
        }
        cx.notify();
    }

    /// Validates the draft, enqueues it through the daemon, then resets the
    /// form. In preview mode (no daemon) it falls back to a local row.
    pub(crate) fn submit_add_download(&mut self, cx: &mut Context<Self>) {
        match self.model.downloads.dialogs.add.validate() {
            Ok(speed_limit) => {
                let add = &self.model.downloads.dialogs.add;
                let url = add.url.clone();
                let dest_path = destination_path(&add.folder, &url);
                let auto = !add.folder_explicit;
                let options = AddOptions {
                    cookie: optional(&add.cookie),
                    referrer: optional(&add.referrer),
                    extra_headers: optional(&add.headers),
                    expected_sha256: optional(&add.sha256),
                    speed_limit_bps: speed_limit,
                    queue_id: add.queue_id,
                    auto_directory: auto,
                    ..Default::default()
                };

                let outcome = self
                    .daemon
                    .as_mut()
                    .map(|daemon| daemon.add_download(&url, &dest_path, &options, true));
                match outcome {
                    Some(Ok(outcome)) if outcome.is_duplicate() => {
                        self.dialog_error =
                            Some("This URL is already in the download queue.".to_string());
                    }
                    Some(Ok(outcome)) if outcome.result.is_ok() => {
                        if outcome.id != 0 {
                            self.model
                                .downloads
                                .add_local_row(outcome.id, url, dest_path);
                        }
                        self.finish_add_success();
                    }
                    Some(Ok(_)) => {
                        self.dialog_error = Some("The daemon rejected the download.".to_string());
                    }
                    Some(Err(_)) => {
                        self.model.connected = false;
                        self.dialog_error = Some("Could not reach the daemon.".to_string());
                    }
                    None if self.live => {
                        self.dialog_error = Some("Could not reach the daemon.".to_string());
                    }
                    None => {
                        let id = self.next_local_id();
                        self.model.downloads.add_local_row(id, url, dest_path);
                        self.finish_add_success();
                    }
                }
            }
            Err(error) => {
                self.dialog_error = Some(error.message().to_string());
            }
        }
        cx.notify();
    }

    fn finish_add_success(&mut self) {
        let default_folder = self.model.default_folder.clone();
        self.model.downloads.dialogs.add.reset(default_folder);
        self.model.downloads.dialogs.close();
        self.dialog_error = None;
    }

    /// Opens the browser confirmation popup with a pending offer.
    #[allow(dead_code)] // Called by the browser-popup entry point once offers are wired.
    pub(crate) fn open_browser_confirm(
        &mut self,
        offer: BrowserOffer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let default_folder = self.model.default_folder.clone();
        self.browser_confirm = Some(BrowserConfirmState::new(offer, default_folder));
        let filename = self
            .browser_confirm
            .as_ref()
            .map(|state| state.offer.filename.clone())
            .unwrap_or_default();
        self.begin_text_edit(TextTarget::BrowserFilename, &filename);
        window.focus(&self.dialog_focus.browser_filename, cx);
        cx.notify();
    }

    pub(crate) fn close_browser_confirm(&mut self, cx: &mut Context<Self>) {
        self.browser_confirm = None;
        cx.notify();
    }

    pub(crate) fn edit_browser_field(
        &mut self,
        field: BrowserField,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" => {
                self.close_browser_confirm(cx);
                return;
            }
            "enter" => {
                self.submit_browser_confirm(cx);
                return;
            }
            _ => {}
        }
        let Some(state) = self.browser_confirm.as_mut() else {
            return;
        };
        let current = match field {
            BrowserField::Filename => state.offer.filename.clone(),
            BrowserField::Folder => state.folder.clone(),
        };
        if let EditResult::Changed(value) =
            self.edit_text(field.target(), &current, field.capacity(), event, cx)
            && let Some(state) = self.browser_confirm.as_mut()
        {
            match field {
                BrowserField::Filename => state.offer.filename = value,
                BrowserField::Folder => state.folder = value,
            }
        }
        cx.notify();
    }

    /// Confirms the offer through the daemon, or locally in preview mode.
    pub(crate) fn submit_browser_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.browser_confirm.as_ref() else {
            return;
        };
        let (url, dest_path) = match state.validate() {
            Ok(dest_path) => (state.offer.url.clone(), dest_path),
            Err(message) => {
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.error = Some(message.to_string());
                }
                cx.notify();
                return;
            }
        };

        let outcome = self
            .daemon
            .as_mut()
            .map(|daemon| daemon.add_download(&url, &dest_path, &AddOptions::default(), false));
        match outcome {
            Some(Ok(outcome)) if outcome.is_duplicate() => {
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.duplicate = true;
                }
            }
            Some(Ok(outcome)) if outcome.result.is_ok() => {
                if outcome.id != 0 {
                    self.model
                        .downloads
                        .add_local_row(outcome.id, url, dest_path);
                }
                self.browser_confirm = None;
            }
            Some(Ok(_)) => {
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.error = Some("The daemon rejected the download.".to_string());
                }
            }
            Some(Err(_)) => {
                self.model.connected = false;
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.error = Some("Could not reach the daemon.".to_string());
                }
            }
            None if self.live => {
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.error = Some("Could not reach the daemon.".to_string());
                }
            }
            None => {
                let id = self.next_local_id();
                self.model.downloads.add_local_row(id, url, dest_path);
                self.browser_confirm = None;
            }
        }
        cx.notify();
    }

    pub(super) fn next_local_id(&self) -> u32 {
        self.model
            .downloads
            .rows()
            .iter()
            .map(|row| row.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Opens the "delete file" confirmation for a row.
    pub(crate) fn open_delete_confirm(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(path) = self
            .model
            .downloads
            .row(id)
            .map(|row| row.dest_path.clone())
        else {
            return;
        };
        let dialogs = &mut self.model.downloads.dialogs;
        dialogs.delete_confirm_path = path;
        dialogs.open(Dialog::DeleteConfirm);
        self.delete_confirm_id = Some(id);
        cx.notify();
    }

    pub(crate) fn close_details(&mut self, cx: &mut Context<Self>) {
        self.model.downloads.dialogs.close();
        self.model.downloads.dialogs.details_id = None;
        self.details = None;
        cx.notify();
    }

    pub(crate) fn cancel_delete_confirm(&mut self, cx: &mut Context<Self>) {
        self.delete_confirm_id = None;
        let dialogs = &mut self.model.downloads.dialogs;
        dialogs.delete_confirm_path.clear();
        dialogs.close();
        cx.notify();
    }

    /// Removes the row and its file. The daemon's removal event also drops the
    /// row; applying it locally keeps the preview UI responsive.
    pub(crate) fn confirm_delete_file(&mut self, cx: &mut Context<Self>) {
        let id = self.delete_confirm_id.take();
        let dialogs = &mut self.model.downloads.dialogs;
        dialogs.delete_confirm_path.clear();
        dialogs.close();
        if let Some(id) = id {
            let removed = super::root::command_applies(
                self.daemon.as_mut().map(|daemon| daemon.remove(id, true)),
            );
            if removed {
                self.model.downloads.remove_row(id);
                self.model.downloads.sync_selection();
            }
        }
        cx.notify();
    }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// `filename_valid()`: a plain file name, never `.`/`..` or a path.
pub(crate) fn filename_valid(filename: &str) -> bool {
    !filename.is_empty()
        && filename != "."
        && filename != ".."
        && !filename.contains('/')
        && !filename.contains('\\')
}

/// `path_filename_from_url()`: the last URL path segment, percent-decoded,
/// with unsafe names replaced by a generic file name.
pub(crate) fn filename_from_url(url: &str) -> String {
    let trimmed = url.split(['?', '#']).next().unwrap_or("");
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let name = if name.is_empty() {
        "download.bin"
    } else {
        name
    };
    let decoded = percent_decode_name(name);
    let chosen = if safe_disposition_name(&decoded) {
        decoded
    } else if safe_disposition_name(name) {
        name.to_string()
    } else {
        "download.bin".to_string()
    };
    truncate_utf8(chosen, 511)
}

fn percent_decode_name(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
        {
            let escaped = high * 16 + low;
            if escaped >= 32 && escaped != 127 && escaped != b'/' && escaped != b'\\' {
                decoded.push(escaped);
                index += 3;
                continue;
            }
        }
        decoded.push(byte);
        index += 1;
    }
    String::from_utf8(decoded).unwrap_or_else(|_| name.to_string())
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn safe_disposition_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name
            .chars()
            .any(|character| character.is_control() || character == '/' || character == '\\')
}

/// Clamp to a byte budget without splitting a UTF-8 code point.
fn truncate_utf8(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn join_folder(folder: &str, filename: &str) -> String {
    let folder = folder.trim_end_matches('/');
    if folder.is_empty() {
        filename.to_string()
    } else {
        format!("{folder}/{filename}")
    }
}

fn destination_path(folder: &str, url: &str) -> String {
    join_folder(folder, &filename_from_url(url))
}

/// Normalize an optional request field: empty input becomes `None`.
fn optional(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

fn media_label(media_kind: u32) -> Option<&'static str> {
    match media_kind {
        BROWSER_MEDIA_HLS => Some("HLS stream"),
        BROWSER_MEDIA_DASH => Some("DASH stream"),
        BROWSER_MEDIA_VIDEO => Some("Direct video"),
        _ => None,
    }
}

fn context_lines(flags: u32) -> Vec<&'static str> {
    let mut lines = Vec::new();
    if flags != 0 {
        lines.push(if flags & BROWSER_HAS_COOKIE != 0 {
            "Includes browser cookies"
        } else {
            "Includes browser request headers"
        });
        lines.push(
            if flags & (BROWSER_HAS_USER_AGENT | BROWSER_HAS_REFERER)
                == (BROWSER_HAS_USER_AGENT | BROWSER_HAS_REFERER)
            {
                "User agent and referer available"
            } else if flags & BROWSER_HAS_USER_AGENT != 0 {
                "User agent available"
            } else if flags & BROWSER_HAS_REFERER != 0 {
                "Referer available"
            } else {
                "Confirm to use this browser session"
            },
        );
    }
    lines
}

fn file_size_label(total_bytes: u64) -> String {
    if total_bytes == 0 {
        "File size · unknown".to_string()
    } else {
        format!("File size · {}", format_bytes(total_bytes))
    }
}

// ---------------------------------------------------------------------------
// Add-download modal
// ---------------------------------------------------------------------------

pub(super) fn add_download_dialog(
    model: &AppModel,
    focus: &DialogFocus,
    edit: &EditState,
    error: Option<&str>,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    if !model.downloads.dialogs.is_open(Dialog::AddDownload) {
        return None;
    }

    let palette = colors();
    let draft = &model.downloads.dialogs.add;
    let advanced = draft.advanced;

    let mut body = div()
        .id("add-fields")
        .flex()
        .flex_col()
        .gap(px(8.))
        .flex_1()
        .min_h(px(0.))
        .px(px(20.))
        .py(px(14.))
        .overflow_y_scroll()
        .child(text_field(
            "add-url",
            TextTarget::AddUrl,
            "URL",
            &draft.url,
            "https://example.com/file.zip",
            &focus.add_url,
            edit,
            window,
            move |this, event, cx| this.edit_add_field(AddField::Url, event, cx),
            cx,
        ))
        .child(field_label("Save to", palette))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    text_input(
                        "add-folder",
                        TextTarget::AddFolder,
                        &draft.folder,
                        "",
                        &focus.add_folder,
                        edit,
                        window,
                        move |this, event, cx| this.edit_add_field(AddField::Folder, event, cx),
                        cx,
                    )
                    .flex_1()
                    .min_w(px(0.)),
                )
                .child({
                    dialog_button(
                        "add-browse",
                        "Choose folder",
                        false,
                        cx,
                        move |this, window, cx| {
                            this.pick_add_folder(window, cx);
                        },
                    )
                }),
        )
        .child(advanced_toggle(advanced, cx));

    if advanced {
        body = body
            .child(text_field(
                "add-cookie",
                TextTarget::AddCookie,
                "Cookie",
                &draft.cookie,
                "session=…",
                &focus.add_cookie,
                edit,
                window,
                move |this, event, cx| this.edit_add_field(AddField::Cookie, event, cx),
                cx,
            ))
            .child(text_field(
                "add-referrer",
                TextTarget::AddReferrer,
                "Referrer",
                &draft.referrer,
                "https://example.com/page",
                &focus.add_referrer,
                edit,
                window,
                move |this, event, cx| this.edit_add_field(AddField::Referrer, event, cx),
                cx,
            ))
            .child(text_field(
                "add-headers",
                TextTarget::AddHeaders,
                "Extra headers",
                &draft.headers,
                "Authorization: Bearer …",
                &focus.add_headers,
                edit,
                window,
                move |this, event, cx| this.edit_add_field(AddField::Headers, event, cx),
                cx,
            ))
            .child(text_field(
                "add-sha256",
                TextTarget::AddSha256,
                "SHA-256",
                &draft.sha256,
                "Optional checksum",
                &focus.add_sha256,
                edit,
                window,
                move |this, event, cx| this.edit_add_field(AddField::Sha256, event, cx),
                cx,
            ))
            .child(queue_field(model, palette))
            .child(text_field(
                "add-speed",
                TextTarget::AddSpeed,
                "Speed limit (bytes/sec, 0 = unlimited)",
                &draft.speed_limit_text,
                "0",
                &focus.add_speed,
                edit,
                window,
                move |this, event, cx| this.edit_add_field(AddField::SpeedLimit, event, cx),
                cx,
            ));
    }

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .border_t_1()
        .border_color(color(palette.border))
        .child(div().flex_1())
        .child(dialog_button(
            "add-cancel",
            "Cancel",
            false,
            cx,
            |this, _, cx| {
                this.close_add_download(cx);
            },
        ))
        .child(
            dialog_button("add-submit", "Download", true, cx, |this, _, cx| {
                this.submit_add_download(cx);
            })
            .debug_selector(|| "add-download-submit".to_string()),
        );

    Some(
        div()
            .id("add-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(palette.modal_shade))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_add_download(cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("add-dialog")
                    .w(px(520.))
                    .max_h(relative(0.85))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(color(palette.surface))
                    .border_1()
                    .border_color(color(palette.border))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                    )
                    .child(dialog_header(
                        "add",
                        "New download",
                        palette,
                        cx,
                        |this, cx| this.close_add_download(cx),
                    ))
                    .child(body)
                    .child(error_line(error, palette))
                    .child(footer),
            ),
    )
}

fn advanced_toggle(advanced: bool, cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    div()
        .id("add-toggle-advanced")
        .py(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(color(palette.accent))
        .cursor_pointer()
        .hover(|style| style.text_color(color(palette.accent_hover)))
        .on_click(cx.listener(|this, _, _, cx| this.toggle_add_advanced(cx)))
        .child(if advanced {
            "Hide advanced options"
        } else {
            "Show advanced options"
        })
}

fn queue_field(model: &AppModel, palette: &ThemePalette) -> Div {
    let queues = model.downloads.queues();
    let selected = model.downloads.dialogs.add.queue_id;
    let value = queues
        .iter()
        .find(|queue| queue.id == selected)
        .or_else(|| queues.first())
        .map(|queue| queue.name.clone())
        .unwrap_or_else(|| "Default queue".to_string());
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(field_label("Queue", palette))
        .child(
            div()
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(color(palette.bg))
                .border_1()
                .border_color(color(palette.border))
                .text_size(px(13.))
                .child(value),
        )
}

// ---------------------------------------------------------------------------
// Browser confirmation popup
// ---------------------------------------------------------------------------

pub(super) fn browser_confirm_dialog(
    state: Option<&BrowserConfirmState>,
    focus: &DialogFocus,
    edit: &EditState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    let state = state?;
    let palette = colors();

    let mut body = div()
        .id("browser-fields")
        .flex()
        .flex_col()
        .gap(px(8.))
        .flex_1()
        .min_h(px(0.))
        .px(px(20.))
        .py(px(16.))
        .overflow_y_scroll()
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .child("Review download"),
        );

    if let Some(media) = media_label(state.offer.media_kind) {
        body = body.child(
            div()
                .text_size(px(12.))
                .text_color(color(palette.muted))
                .child(media),
        );
    }

    body = body
        .child(field_label("Download URL", palette))
        .child(
            div()
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(color(palette.bg))
                .border_1()
                .border_color(color(palette.border))
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(color(palette.muted))
                        .child(state.offer.url.clone()),
                ),
        )
        .child(text_field(
            "browser-filename",
            TextTarget::BrowserFilename,
            "Save as",
            &state.offer.filename,
            "file.zip",
            &focus.browser_filename,
            edit,
            window,
            move |this, event, cx| this.edit_browser_field(BrowserField::Filename, event, cx),
            cx,
        ))
        .child(field_label("Destination folder", palette))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    text_input(
                        "browser-folder",
                        TextTarget::BrowserFolder,
                        &state.folder,
                        "",
                        &focus.browser_folder,
                        edit,
                        window,
                        move |this, event, cx| {
                            this.edit_browser_field(BrowserField::Folder, event, cx)
                        },
                        cx,
                    )
                    .flex_1()
                    .min_w(px(0.)),
                )
                .child({
                    let folder_focus = focus.browser_folder.clone();
                    dialog_button(
                        "browser-browse",
                        "Browse…",
                        false,
                        cx,
                        move |_, window, cx| {
                            window.focus(&folder_focus, cx);
                            cx.notify();
                        },
                    )
                }),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(color(palette.muted))
                .child(file_size_label(state.offer.total_bytes)),
        );

    for line in context_lines(state.offer.context_flags) {
        body = body.child(
            div()
                .text_size(px(12.))
                .text_color(color(palette.muted))
                .child(line),
        );
    }

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .border_t_1()
        .border_color(color(palette.border))
        .child(div().flex_1())
        .child(dialog_button(
            "browser-cancel",
            "Cancel",
            false,
            cx,
            |this, _, cx| {
                this.close_browser_confirm(cx);
            },
        ))
        .child(
            dialog_button("browser-submit", "Download", true, cx, |this, _, cx| {
                this.submit_browser_confirm(cx);
            })
            .debug_selector(|| "browser-confirm-submit".to_string()),
        );

    Some(
        div()
            .id("browser-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(palette.modal_shade))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_browser_confirm(cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("browser-dialog")
                    .w(px(480.))
                    .max_h(relative(0.85))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(color(palette.surface))
                    .border_1()
                    .border_color(color(palette.border))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                    )
                    .child(dialog_header(
                        "browser",
                        "Browser download",
                        palette,
                        cx,
                        |this, cx| this.close_browser_confirm(cx),
                    ))
                    .child(body)
                    .child(error_line(state.error.as_deref(), palette))
                    .child(footer),
            ),
    )
}

// ---------------------------------------------------------------------------
// Details and delete-file confirmation modals
// ---------------------------------------------------------------------------

/// Shows the row plus the daemon's persisted request options
/// (`MSG_GET_DETAILS_V2`).
pub(super) fn details_dialog(
    model: &AppModel,
    details: Option<&DownloadDetails>,
    focus: &DialogFocus,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    if !model.downloads.dialogs.is_open(Dialog::Details) {
        return None;
    }
    let palette = colors();
    let id = model.downloads.dialogs.details_id;
    let row = id.and_then(|id| model.downloads.row(id));

    let mut body = div()
        .id("details-fields")
        .flex()
        .flex_col()
        .gap(px(8.))
        .flex_1()
        .min_h(px(0.))
        .px(px(20.))
        .py(px(14.))
        .overflow_y_scroll();
    match row {
        Some(row) => {
            let eta = if row.has_v2 {
                crate::model::format_eta(row.eta_seconds)
            } else {
                "—".to_string()
            };
            for (label, value) in [
                ("Status", row.status.as_str().to_string()),
                ("URL", row.url.clone()),
                ("Destination", row.dest_path.clone()),
                (
                    "Progress",
                    format!("{:.1}%", row.progress.clamp(0.0, 1.0) * 100.0),
                ),
                (
                    "Transferred",
                    format!(
                        "{} / {}",
                        format_bytes(row.bytes_received),
                        format_bytes(row.total_bytes)
                    ),
                ),
                ("Speed", format!("{}/s", format_bytes(row.speed_bps))),
                ("ETA", eta),
            ] {
                body = body.child(detail_line(label, &value, palette));
            }
            if !row.error.is_empty() {
                body = body.child(detail_line("Error", &row.error, palette));
            }
        }
        None => {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(color(palette.muted))
                    .child("This download is no longer in the list."),
            );
        }
    }

    if let Some(details) = details {
        let mut options = vec![
            ("Speed limit", format!("{} B/s", details.speed_limit_bps)),
            ("Cookie", details.cookie.clone()),
            ("Referrer", details.referrer.clone()),
            ("Extra headers", details.extra_headers.clone()),
            ("Expected SHA-256", details.expected_sha256.clone()),
            ("Auth user", details.auth_user.clone()),
        ];
        if !details.auth_user.is_empty() || details.has_password {
            options.push((
                "Password",
                if details.has_password {
                    "stored".to_string()
                } else {
                    "not set".to_string()
                },
            ));
        }
        for (label, value) in options {
            if value.is_empty() {
                continue;
            }
            body = body.child(detail_line(label, &value, palette));
        }
    } else if row.is_some() {
        body = body.child(
            div()
                .text_size(px(11.))
                .text_color(color(palette.muted))
                .child("Request options are unavailable."),
        );
    }

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .border_t_1()
        .border_color(color(palette.border))
        .child(div().flex_1())
        .child(dialog_button(
            "details-close",
            "Close",
            true,
            cx,
            |this, _, cx| this.close_details(cx),
        ));

    Some(
        div()
            .id("details-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(palette.modal_shade))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_details(cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("details-dialog")
                    .track_focus(&focus.details)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            this.close_details(cx);
                        }
                    }))
                    .w(px(580.))
                    .max_h(relative(0.85))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(color(palette.surface))
                    .border_1()
                    .border_color(color(palette.border))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                    )
                    .child(dialog_header(
                        "details",
                        "Download details",
                        palette,
                        cx,
                        |this, cx| this.close_details(cx),
                    ))
                    .child(body)
                    .child(footer),
            ),
    )
}

/// Confirms removing a row together with its file (`delete_file == true`).
pub(super) fn delete_confirm_dialog(
    model: &AppModel,
    focus: &DialogFocus,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    if !model.downloads.dialogs.is_open(Dialog::DeleteConfirm) {
        return None;
    }
    let palette = colors();
    let path = model.downloads.dialogs.delete_confirm_path.clone();

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .border_t_1()
        .border_color(color(palette.border))
        .child(div().flex_1())
        .child(dialog_button(
            "delete-confirm-cancel",
            "Cancel",
            false,
            cx,
            |this, _, cx| {
                this.cancel_delete_confirm(cx);
            },
        ))
        .child(dialog_button(
            "delete-confirm-yes",
            "Delete file",
            true,
            cx,
            |this, _, cx| this.confirm_delete_file(cx),
        ));

    Some(
        div()
            .id("delete-confirm-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(palette.modal_shade))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.cancel_delete_confirm(cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("delete-confirm-dialog")
                    .track_focus(&focus.delete_confirm)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            this.cancel_delete_confirm(cx);
                        }
                    }))
                    .w(px(520.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(color(palette.surface))
                    .border_1()
                    .border_color(color(palette.border))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                    )
                    .child(dialog_header(
                        "delete",
                        "Delete download file",
                        palette,
                        cx,
                        |this, cx| this.cancel_delete_confirm(cx),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .px(px(20.))
                            .py(px(16.))
                            .text_size(px(12.))
                            .child(
                                div().child("Delete this download record and its file from disk?"),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(color(palette.muted))
                                    .child(path),
                            ),
                    )
                    .child(footer),
            ),
    )
}

fn detail_line(label: &'static str, value: &str, palette: &ThemePalette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(palette.muted))
                .child(label),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(color(palette.text))
                .child(value.to_string()),
        )
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

fn dialog_header(
    id: &'static str,
    title: &'static str,
    palette: &ThemePalette,
    cx: &mut Context<RootView>,
    on_close: impl Fn(&mut RootView, &mut Context<RootView>) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(48.))
        .px(px(17.))
        .border_b_1()
        .border_color(color(palette.border))
        .child(
            div()
                .w(px(23.))
                .h(px(23.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(color(palette.accent_dim))
                .text_color(color(palette.white))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .child("c"),
        )
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(13.))
                .child("cdm"),
        )
        .child(
            div()
                .ml_auto()
                .text_size(px(12.))
                .text_color(color(palette.muted))
                .child(title),
        )
        .child(
            div()
                .id(format!("{id}-close"))
                .ml(px(6.))
                .w(px(26.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .text_size(px(16.))
                .text_color(color(palette.muted))
                .cursor_pointer()
                .debug_selector(move || format!("{id}-close"))
                .hover(|style| {
                    style
                        .bg(color(palette.surface2))
                        .text_color(color(palette.text))
                })
                .on_click(cx.listener(move |this, _, _, cx| on_close(this, cx)))
                .child("×"),
        )
}

fn field_label(text: &str, palette: &ThemePalette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(color(palette.text))
        .child(text.to_owned())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn text_field(
    id: &'static str,
    target: TextTarget,
    label: &str,
    value: &str,
    placeholder: &str,
    focus: &FocusHandle,
    edit: &EditState,
    window: &Window,
    on_key: impl Fn(&mut RootView, &KeyDownEvent, &mut Context<RootView>) + 'static,
    cx: &mut Context<RootView>,
) -> Div {
    let palette = colors();
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(field_label(label, palette))
        .child(text_input(
            id,
            target,
            value,
            placeholder,
            focus,
            edit,
            window,
            on_key,
            cx,
        ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn text_input(
    id: &'static str,
    target: TextTarget,
    value: &str,
    placeholder: &str,
    focus: &FocusHandle,
    edit: &EditState,
    window: &Window,
    on_key: impl Fn(&mut RootView, &KeyDownEvent, &mut Context<RootView>) + 'static,
    cx: &mut Context<RootView>,
) -> Stateful<Div> {
    let palette = colors();
    let focused = focus.is_focused(window);
    let focus_handle = focus.clone();
    let click_value = value.to_string();
    let cursor = focused.then(|| edit.cursor_for(target)).flatten();
    let has_value = !value.is_empty();
    let display = if target.is_secret() {
        "•".repeat(value.chars().count())
    } else {
        value.to_string()
    };

    div()
        .id(id)
        .h(px(36.))
        .px(px(10.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(px(6.))
        .bg(color(palette.bg))
        .border_1()
        .border_color(if focused {
            color(palette.accent)
        } else {
            color(palette.border)
        })
        .text_size(px(13.))
        .cursor_text()
        .track_focus(focus)
        .debug_selector(move || id.to_string())
        .relative()
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                window.focus(&focus_handle, cx);
                this.place_text_cursor(target, &click_value, event.position.x, window);
                cx.notify();
            }),
        )
        .child(text_content(
            &display,
            placeholder,
            cursor,
            has_value,
            palette,
        ))
        .child(super::editing::input_handler_canvas(
            target,
            focus,
            cx.entity(),
        ))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            on_key(this, event, cx);
        }))
}

/// Render the field contents with a visible caret and selection highlight.
pub(super) fn text_content(
    value: &str,
    placeholder: &str,
    cursor: Option<CursorInfo>,
    has_value: bool,
    palette: &ThemePalette,
) -> Div {
    let text_color = if has_value {
        color(palette.text)
    } else {
        color(palette.muted)
    };
    let row = div()
        .flex()
        .items_center()
        .flex_1()
        .min_w(px(0.))
        .overflow_hidden()
        .whitespace_nowrap();

    let Some(cursor) = cursor.filter(|_| has_value || cursor.is_some()) else {
        return row.child(div().truncate().text_color(text_color).child(if has_value {
            value.to_string()
        } else {
            placeholder.to_string()
        }));
    };

    let (before, selected, after) = split_at_cursor(value, cursor);
    let mut row = row;
    if !before.is_empty() {
        row = row.child(div().text_color(text_color).child(before));
    }
    if let Some(selected) = selected {
        row = row.child(
            div()
                .bg(color(palette.accent_dim))
                .text_color(text_color)
                .child(selected),
        );
    } else {
        row = row.child(
            div()
                .w(px(1.))
                .h(px(16.))
                .flex_shrink_0()
                .bg(color(palette.accent)),
        );
    }
    if !after.is_empty() {
        row = row.child(div().text_color(text_color).child(after));
    }
    row
}

/// Split the value into the text before the caret, the selected range, and the
/// remaining text. Character indices become byte indices here.
pub(super) fn split_at_cursor(value: &str, cursor: CursorInfo) -> (String, Option<String>, String) {
    let char_to_byte = |index: usize| {
        value
            .char_indices()
            .nth(index)
            .map(|(byte, _)| byte)
            .unwrap_or(value.len())
    };
    if let Some((start, end)) = cursor.selection {
        let start_byte = char_to_byte(start);
        let end_byte = char_to_byte(end);
        return (
            value[..start_byte].to_string(),
            Some(value[start_byte..end_byte].to_string()),
            value[end_byte..].to_string(),
        );
    }
    let byte = char_to_byte(cursor.cursor);
    (value[..byte].to_string(), None, value[byte..].to_string())
}

fn dialog_button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    cx: &mut Context<RootView>,
    on_click: impl Fn(&mut RootView, &mut Window, &mut Context<RootView>) + 'static,
) -> Stateful<Div> {
    let palette = colors();
    let (background, foreground, hover) = if primary {
        (palette.accent, palette.bg, palette.accent_hover)
    } else {
        (palette.surface2, palette.text, palette.border)
    };

    div()
        .id(id)
        .h(px(34.))
        .min_w(px(88.))
        .px(px(15.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(color(background))
        .text_color(color(foreground))
        .text_size(px(13.))
        .when(primary, |element| element.font_weight(FontWeight::BOLD))
        .cursor_pointer()
        .hover(move |style| style.bg(color(hover)))
        .on_click(cx.listener(move |this, _, window, cx| {
            on_click(this, window, cx);
        }))
        .child(label)
}

fn error_line(error: Option<&str>, palette: &ThemePalette) -> Div {
    div()
        .min_h(px(18.))
        .px(px(20.))
        .pb(px(4.))
        .text_size(px(12.))
        .text_color(color(palette.status_error))
        .child(error.unwrap_or("").to_string())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DraftError;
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
    fn add_dialog_types_after_clicking_the_toolbar_button(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        draw(cx);
        click(cx, "action-add");
        draw(cx);

        cx.simulate_input("https://example.com/a.zip");

        view.read_with(cx, |view, _| {
            assert!(view.model.downloads.dialogs.is_open(Dialog::AddDownload));
            assert_eq!(
                view.model.downloads.dialogs.add.url,
                "https://example.com/a.zip"
            );
        });
    }

    #[gpui::test]
    fn clicking_the_folder_field_marks_it_explicit(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update_in(cx, |view, window, cx| view.open_add_download(window, cx));
        draw(cx);
        assert!(!view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.add.folder_explicit
        }));
        click(cx, "add-folder");
        assert!(view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.add.folder_explicit
        }));
    }

    #[gpui::test]
    fn close_button_dismisses_the_add_dialog(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update_in(cx, |view, window, cx| view.open_add_download(window, cx));
        draw(cx);
        click(cx, "add-close");
        draw(cx);
        assert!(!view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.is_open(Dialog::AddDownload)
        }));
    }

    #[gpui::test]
    fn escape_and_backdrop_close_the_add_dialog(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update_in(cx, |view, window, cx| view.open_add_download(window, cx));
        draw(cx);
        assert!(view.read_with(cx, |view, _| {
            view.model.downloads.dialogs.is_open(Dialog::AddDownload)
        }));

        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(
            !view.read_with(cx, |view, _| {
                view.model.downloads.dialogs.is_open(Dialog::AddDownload)
            }),
            "escape should close the modal"
        );

        view.update_in(cx, |view, window, cx| view.open_add_download(window, cx));
        draw(cx);
        cx.simulate_click(gpui::point(px(2.), px(2.)), Modifiers::none());
        draw(cx);
        assert!(
            !view.read_with(cx, |view, _| {
                view.model.downloads.dialogs.is_open(Dialog::AddDownload)
            }),
            "a backdrop click should close the modal"
        );
    }

    #[gpui::test]
    fn url_field_accepts_clipboard_paste(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update_in(cx, |view, window, cx| {
            view.open_add_download(window, cx);
        });
        draw(cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
            "https://example.com/pasted.zip\n".to_string(),
        ));

        cx.simulate_keystrokes("ctrl-v");

        view.read_with(cx, |view, _| {
            assert_eq!(
                view.model.downloads.dialogs.add.url,
                "https://example.com/pasted.zip"
            );
        });
    }

    #[gpui::test]
    fn add_dialog_rejects_non_http_url(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update_in(cx, |view, window, cx| {
            view.open_add_download(window, cx);
        });
        draw(cx);

        cx.simulate_input("ftp://example.com/file.zip");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.dialogs.add.url.clone()),
            "ftp://example.com/file.zip"
        );

        draw(cx);
        click(cx, "add-download-submit");

        view.read_with(cx, |view, _| {
            assert!(view.model.downloads.dialogs.is_open(Dialog::AddDownload));
            assert_eq!(
                view.dialog_error.as_deref(),
                Some(DraftError::InvalidUrl.message())
            );
            assert_eq!(view.model.total_count(), 10);
            assert_eq!(
                view.model.downloads.dialogs.add.url,
                "ftp://example.com/file.zip"
            );
        });
    }

    #[gpui::test]
    fn add_dialog_resets_after_successful_submit(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        let default_folder = view.read_with(cx, |view, _| view.model.default_folder.clone());

        view.update_in(cx, |view, window, cx| {
            view.open_add_download(window, cx);
            view.model.downloads.dialogs.add.advanced = true;
            view.model.downloads.dialogs.add.cookie = "session=1".to_string();
            view.model.downloads.dialogs.add.sha256 = "abc123".to_string();
            view.model.downloads.dialogs.add.speed_limit_text = "1024".to_string();
            cx.notify();
        });
        draw(cx);

        cx.simulate_input("https://example.com/files/report.pdf");
        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.dialogs.add.url.clone()),
            "https://example.com/files/report.pdf"
        );

        draw(cx);
        click(cx, "add-download-submit");

        view.read_with(cx, |view, _| {
            assert!(!view.model.downloads.dialogs.is_open(Dialog::AddDownload));
            assert!(view.dialog_error.is_none());

            let add = &view.model.downloads.dialogs.add;
            assert!(add.url.is_empty());
            assert!(add.cookie.is_empty());
            assert!(add.sha256.is_empty());
            assert!(!add.advanced);
            assert_eq!(add.speed_limit_text, "0");
            assert_eq!(add.folder, default_folder);

            assert_eq!(view.model.total_count(), 11);
            let row = &view.model.downloads.rows()[0];
            assert_eq!(row.url, "https://example.com/files/report.pdf");
            assert_eq!(row.dest_path, format!("{default_folder}/report.pdf"));
        });
    }

    #[gpui::test]
    fn add_dialog_accepts_clipboard_paste(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        view.update_in(cx, |view, window, cx| {
            view.open_add_download(window, cx);
        });
        draw(cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
            "https://paste.example/file.zip\n".to_string(),
        ));
        cx.simulate_keystrokes("ctrl-v");

        assert_eq!(
            view.read_with(cx, |view, _| view.model.downloads.dialogs.add.url.clone()),
            "https://paste.example/file.zip"
        );
    }

    #[test]
    fn filename_and_url_helpers_match_the_c_rules() {
        assert!(filename_valid("report.pdf"));
        assert!(filename_valid("archive.tar.zst"));
        assert!(!filename_valid(""));
        assert!(!filename_valid("."));
        assert!(!filename_valid(".."));
        assert!(!filename_valid("a/b"));
        assert!(!filename_valid("a\\b"));

        assert_eq!(
            filename_from_url("https://example.com/a/b/file.zip?token=1#top"),
            "file.zip"
        );
        assert_eq!(filename_from_url("https://example.com/"), "download.bin");
        assert_eq!(filename_from_url("https://example.com"), "example.com");
        assert_eq!(
            filename_from_url("https://example.com/report%20final.pdf"),
            "report final.pdf"
        );
        assert_eq!(
            filename_from_url("https://example.com/a%2Fb.bin"),
            "a%2Fb.bin"
        );
        assert_eq!(filename_from_url("https://example.com/.."), "download.bin");
    }

    #[test]
    fn browser_confirm_validates_url_filename_and_folder() {
        let offer = BrowserOffer {
            offer_id: 7,
            url: "https://example.com/core-tool.tar.zst".to_string(),
            filename: "core-tool.tar.zst".to_string(),
            total_bytes: 84_600_000,
            context_flags: BROWSER_HAS_COOKIE | BROWSER_HAS_USER_AGENT,
            media_kind: 0,
        };
        let mut state = BrowserConfirmState::new(offer, "/home/me/Downloads");
        assert_eq!(
            state.validate(),
            Ok("/home/me/Downloads/core-tool.tar.zst".to_string())
        );

        state.offer.url = "ftp://example.com/file".to_string();
        assert!(state.validate().is_err());

        state.offer.url = "https://example.com/file".to_string();
        state.offer.filename = "nested/file.zip".to_string();
        assert!(state.validate().is_err());

        state.offer.filename = "file.zip".to_string();
        state.folder.clear();
        assert!(state.validate().is_err());
    }
}
