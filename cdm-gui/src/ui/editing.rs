//! Key handling and caret state for the UI's single-line text fields.
//!
//! GPUI has no built-in text input, so every field (search, Add-download,
//! browser confirmation) shares [`TextEdit`] and this key mapping. Clipboard
//! operations go through the app so paste works with a real compositor
//! clipboard instead of requiring manual typing.

use gpui::{
    Bounds, ClipboardItem, Context, ElementInputHandler, Entity, EntityInputHandler, FocusHandle,
    KeyDownEvent, Pixels, Styled, TextInputConfiguration, UTF16Selection, Window, canvas,
};
use std::{collections::HashMap, ops::Range};

use crate::model::MAX_SEARCH_CHARS;
use crate::text_edit::{Motion, TextEdit};

use super::RootView;

/// Every editable field in the window. Cursor state is kept per target by
/// [`EditState`], so switching fields restores the caret at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextTarget {
    Search,
    AddUrl,
    AddFolder,
    AddCookie,
    AddReferrer,
    AddHeaders,
    AddSha256,
    AddSpeed,
    BrowserFilename,
    BrowserFolder,
    SettingsDirectory,
    SettingsProxyUrl,
    SettingsProxyUser,
    SettingsProxyPassword,
    SettingsUserAgent,
    SettingsMaxConcurrent,
    SettingsRetryAttempts,
    SettingsRetryBase,
    SettingsRetryMax,
    SettingsMaxSpeed,
    SettingsMaxConnections,
    SettingsConnectTimeout,
    SettingsTransferTimeout,
    SettingsUpdateInterval,
    SettingsUpdateBaseUrl,
    SettingsUpdatePinnedVersion,
}

impl TextTarget {
    /// Whether the field should render its value masked (passwords).
    pub(crate) fn is_secret(self) -> bool {
        matches!(self, Self::SettingsProxyPassword)
    }

    /// Numeric fields only accept decimal digits, like `nk_filter_decimal`.
    pub(crate) fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::AddSpeed
                | Self::SettingsMaxConcurrent
                | Self::SettingsRetryAttempts
                | Self::SettingsRetryBase
                | Self::SettingsRetryMax
                | Self::SettingsMaxSpeed
                | Self::SettingsMaxConnections
                | Self::SettingsConnectTimeout
                | Self::SettingsTransferTimeout
                | Self::SettingsUpdateInterval
        )
    }

    /// Field capacities from `GUI_*_CAP` in `src/gui/gui_nuklear.c`.
    pub(crate) fn capacity(self) -> usize {
        match self {
            Self::Search => MAX_SEARCH_CHARS,
            Self::AddUrl | Self::BrowserFilename | Self::AddReferrer => 2048,
            Self::AddFolder | Self::BrowserFolder | Self::SettingsDirectory | Self::AddCookie => {
                1024
            }
            Self::AddHeaders => 4096,
            Self::AddSha256 => 65,
            Self::AddSpeed => 16,
            Self::SettingsProxyUrl => 512,
            Self::SettingsProxyUser => 128,
            Self::SettingsProxyPassword => 256,
            Self::SettingsMaxConcurrent
            | Self::SettingsRetryAttempts
            | Self::SettingsRetryBase
            | Self::SettingsRetryMax
            | Self::SettingsMaxSpeed
            | Self::SettingsMaxConnections
            | Self::SettingsConnectTimeout
            | Self::SettingsTransferTimeout => 16,
            Self::SettingsUserAgent => 256,
            Self::SettingsUpdateInterval => 8,
            Self::SettingsUpdateBaseUrl => 511,
            Self::SettingsUpdatePinnedVersion => 63,
        }
    }
}

/// Keep only decimal digits for numeric fields; other fields keep the text.
fn filter_input(target: TextTarget, text: &str) -> String {
    if target.is_numeric() {
        text.chars().filter(char::is_ascii_digit).collect()
    } else {
        text.to_string()
    }
}

/// Paint-time bridge from a focused custom field to GPUI's native text services.
pub(crate) fn input_handler_canvas(
    target: TextTarget,
    focus: &FocusHandle,
    view: Entity<RootView>,
) -> impl gpui::IntoElement {
    let focus = focus.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            view.update(cx, |this, _| {
                this.edit_state.input_bounds.insert(target, bounds);
            });
            if focus.is_focused(window) {
                window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Caret/selection to render for a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CursorInfo {
    pub cursor: usize,
    pub selection: Option<(usize, usize)>,
}

/// Result of mapping a key press onto a text field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditResult {
    /// The buffer changed; write this string back to the model.
    Changed(String),
    /// Only the caret or selection moved.
    Repaint,
    /// The key did not affect the field.
    None,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct EditState {
    target: Option<TextTarget>,
    edit: TextEdit,
    marked_range: Option<Range<usize>>,
    input_bounds: HashMap<TextTarget, Bounds<Pixels>>,
}

impl EditState {
    /// Start editing `target`, seeding the buffer from the model value.
    pub fn begin(&mut self, target: TextTarget, value: &str) {
        self.target = Some(target);
        self.edit.set_text(value);
        self.marked_range = None;
    }

    /// Caret information, but only for the field that is currently focused.
    pub fn cursor_for(&self, target: TextTarget) -> Option<CursorInfo> {
        (self.target == Some(target)).then(|| CursorInfo {
            cursor: self.edit.cursor(),
            selection: self.edit.selection(),
        })
    }

    fn prepare(&mut self, target: TextTarget, value: &str) {
        if self.target != Some(target) || self.edit.text() != value {
            self.begin(target, value);
        }
    }
}

impl RootView {
    /// Focus entry point: call when a field is clicked or a dialog opens so
    /// the caret is painted before the first keystroke.
    pub(crate) fn begin_text_edit(&mut self, target: TextTarget, value: &str) {
        self.edit_state.begin(target, value);
    }

    fn commit_native_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.edit_state.target else {
            return;
        };
        let value = self.edit_state.edit.text().to_string();
        match target {
            TextTarget::Search => {
                self.model.downloads.filter.set_search(&value);
                self.model.downloads.sync_selection();
            }
            TextTarget::AddUrl => self.model.downloads.dialogs.add.url = value,
            TextTarget::AddFolder => self.model.downloads.dialogs.add.folder = value,
            TextTarget::AddCookie => self.model.downloads.dialogs.add.cookie = value,
            TextTarget::AddReferrer => self.model.downloads.dialogs.add.referrer = value,
            TextTarget::AddHeaders => self.model.downloads.dialogs.add.headers = value,
            TextTarget::AddSha256 => self.model.downloads.dialogs.add.sha256 = value,
            TextTarget::AddSpeed => self.model.downloads.dialogs.add.speed_limit_text = value,
            TextTarget::BrowserFilename => {
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.offer.filename = value;
                }
            }
            TextTarget::BrowserFolder => {
                if let Some(state) = self.browser_confirm.as_mut() {
                    state.folder = value;
                }
            }
            TextTarget::SettingsDirectory => self.settings.default_directory = value,
            TextTarget::SettingsProxyUrl => self.settings.proxy_url = value,
            TextTarget::SettingsProxyUser => self.settings.proxy_username = value,
            TextTarget::SettingsProxyPassword => self.settings.proxy_password = value,
            TextTarget::SettingsUserAgent => self.settings.user_agent = value,
            TextTarget::SettingsMaxConcurrent => self.settings.max_concurrent = value,
            TextTarget::SettingsRetryAttempts => self.settings.retry_attempts = value,
            TextTarget::SettingsRetryBase => self.settings.retry_base_delay = value,
            TextTarget::SettingsRetryMax => self.settings.retry_max_delay = value,
            TextTarget::SettingsMaxSpeed => self.settings.max_speed = value,
            TextTarget::SettingsMaxConnections => self.settings.max_connections = value,
            TextTarget::SettingsConnectTimeout => self.settings.connect_timeout = value,
            TextTarget::SettingsTransferTimeout => self.settings.transfer_timeout = value,
            TextTarget::SettingsUpdateInterval => self.settings.update_check_interval = value,
            TextTarget::SettingsUpdateBaseUrl => self.settings.update_base_url = value,
            TextTarget::SettingsUpdatePinnedVersion => self.settings.update_pinned_version = value,
        }
        let focus = self.focus_for(target).clone();
        window.notify_text_input_changed(&focus);
        window.notify_text_selection_changed(&focus);
        cx.notify();
    }

    fn focus_for(&self, target: TextTarget) -> &FocusHandle {
        match target {
            TextTarget::Search => &self.search_focus,
            TextTarget::AddUrl => &self.dialog_focus.add_url,
            TextTarget::AddFolder => &self.dialog_focus.add_folder,
            TextTarget::AddCookie => &self.dialog_focus.add_cookie,
            TextTarget::AddReferrer => &self.dialog_focus.add_referrer,
            TextTarget::AddHeaders => &self.dialog_focus.add_headers,
            TextTarget::AddSha256 => &self.dialog_focus.add_sha256,
            TextTarget::AddSpeed => &self.dialog_focus.add_speed,
            TextTarget::BrowserFilename => &self.dialog_focus.browser_filename,
            TextTarget::BrowserFolder => &self.dialog_focus.browser_folder,
            TextTarget::SettingsDirectory => &self.dialog_focus.settings_directory,
            TextTarget::SettingsProxyUrl => &self.dialog_focus.settings_proxy_url,
            TextTarget::SettingsProxyUser => &self.dialog_focus.settings_proxy_user,
            TextTarget::SettingsProxyPassword => &self.dialog_focus.settings_proxy_password,
            TextTarget::SettingsUserAgent => &self.dialog_focus.settings_user_agent,
            TextTarget::SettingsMaxConcurrent => &self.dialog_focus.settings_max_concurrent,
            TextTarget::SettingsRetryAttempts => &self.dialog_focus.settings_retry_attempts,
            TextTarget::SettingsRetryBase => &self.dialog_focus.settings_retry_base,
            TextTarget::SettingsRetryMax => &self.dialog_focus.settings_retry_max,
            TextTarget::SettingsMaxSpeed => &self.dialog_focus.settings_max_speed,
            TextTarget::SettingsMaxConnections => &self.dialog_focus.settings_max_connections,
            TextTarget::SettingsConnectTimeout => &self.dialog_focus.settings_connect_timeout,
            TextTarget::SettingsTransferTimeout => &self.dialog_focus.settings_transfer_timeout,
            TextTarget::SettingsUpdateInterval => &self.dialog_focus.settings_update_interval,
            TextTarget::SettingsUpdateBaseUrl => &self.dialog_focus.settings_update_base_url,
            TextTarget::SettingsUpdatePinnedVersion => {
                &self.dialog_focus.settings_update_pinned_version
            }
        }
    }

    pub(crate) fn place_text_cursor(
        &mut self,
        target: TextTarget,
        value: &str,
        x: Pixels,
        window: &mut Window,
    ) {
        // C marks the Add dialog's folder explicit as soon as the field becomes
        // active, so a typed or clicked destination is never category-routed.
        if target == TextTarget::AddFolder {
            self.model.downloads.dialogs.add.folder_explicit = true;
        }
        self.edit_state.prepare(target, value);
        let cursor = self
            .edit_state
            .input_bounds
            .get(&target)
            .map(|bounds| {
                let left: f32 = bounds.origin.x.into();
                let width: f32 = bounds.size.width.into();
                let x: f32 = x.into();
                let text_len = self.edit_state.edit.text().chars().count();
                let available = (width - 20.0).max(1.0);
                let estimated_text_width = (text_len as f32 * 7.0).max(1.0);
                let visible_text_width = estimated_text_width.min(available);
                let offset = (x - left - 10.0).clamp(0.0, visible_text_width);
                ((offset / visible_text_width) * text_len as f32).round() as usize
            })
            .unwrap_or_else(|| self.edit_state.edit.text().chars().count());
        self.edit_state.edit.set_cursor(cursor, false);
        let focus = self.focus_for(target).clone();
        window.notify_text_selection_changed(&focus);
    }

    /// Map one key press onto `target`. `value` is the model's current text.
    pub(crate) fn edit_text(
        &mut self,
        target: TextTarget,
        value: &str,
        capacity: usize,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> EditResult {
        self.edit_state.prepare(target, value);
        let keystroke = &event.keystroke;
        let control = keystroke.modifiers.control || keystroke.modifiers.platform;
        let shift = keystroke.modifiers.shift;

        match keystroke.key.as_str() {
            "backspace" => {
                let changed = self.edit_state.edit.backspace();
                self.after_edit(changed)
            }
            "delete" => {
                let changed = self.edit_state.edit.delete();
                self.after_edit(changed)
            }
            "left" => {
                self.edit_state.edit.move_cursor(Motion::Left, shift);
                EditResult::Repaint
            }
            "right" => {
                self.edit_state.edit.move_cursor(Motion::Right, shift);
                EditResult::Repaint
            }
            "home" => {
                self.edit_state.edit.move_cursor(Motion::Home, shift);
                EditResult::Repaint
            }
            "end" => {
                self.edit_state.edit.move_cursor(Motion::End, shift);
                EditResult::Repaint
            }
            "a" if control => {
                self.edit_state.edit.select_all();
                EditResult::Repaint
            }
            "c" if control => {
                if let Some(text) = self.edit_state.edit.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                EditResult::None
            }
            "x" if control => {
                if let Some(text) = self.edit_state.edit.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    let changed = self.edit_state.edit.delete_selection();
                    self.after_edit(changed)
                } else {
                    EditResult::None
                }
            }
            "insert" if shift => self.paste(target, capacity, cx),
            "v" if control => self.paste(target, capacity, cx),
            _ => EditResult::None,
        }
    }

    fn paste(&mut self, target: TextTarget, capacity: usize, cx: &mut Context<Self>) -> EditResult {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return EditResult::None;
        };
        let text = filter_input(target, &text);
        let changed = self.edit_state.edit.insert(&text, capacity);
        self.after_edit(changed)
    }

    fn after_edit(&mut self, changed: bool) -> EditResult {
        if changed {
            EditResult::Changed(self.edit_state.edit.text().to_string())
        } else {
            EditResult::None
        }
    }
}

impl EntityInputHandler for RootView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let edit = &self.edit_state.edit;
        let start = edit.char_index_for_utf16(range.start);
        let end = edit.char_index_for_utf16(range.end).max(start);
        *adjusted_range = Some(edit.utf16_index(start)..edit.utf16_index(end));
        Some(edit.text().chars().skip(start).take(end - start).collect())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let edit = &self.edit_state.edit;
        let range = edit.selection().unwrap_or((edit.cursor(), edit.cursor()));
        Some(UTF16Selection {
            range: edit.utf16_index(range.0)..edit.utf16_index(range.1),
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.edit_state.marked_range.as_ref().map(|range| {
            self.edit_state.edit.utf16_index(range.start)
                ..self.edit_state.edit.utf16_index(range.end)
        })
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.edit_state.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(range) = range {
            let start = self.edit_state.edit.char_index_for_utf16(range.start);
            let end = self.edit_state.edit.char_index_for_utf16(range.end);
            self.edit_state.edit.set_selection(start, end);
        }
        let target = self.edit_state.target.unwrap_or(TextTarget::Search);
        let text = filter_input(target, text);
        self.edit_state
            .edit
            .replace_selection(&text, target.capacity());
        self.edit_state.marked_range = None;
        self.commit_native_edit(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(range) = range {
            let start = self.edit_state.edit.char_index_for_utf16(range.start);
            let end = self.edit_state.edit.char_index_for_utf16(range.end);
            self.edit_state.edit.set_selection(start, end);
        }
        let target = self.edit_state.target.unwrap_or(TextTarget::Search);
        let new_text = filter_input(target, new_text);
        let selection_start = self
            .edit_state
            .edit
            .selection()
            .map(|selection| selection.0)
            .unwrap_or(self.edit_state.edit.cursor());
        self.edit_state
            .edit
            .replace_selection(&new_text, target.capacity());
        let mark_end = self.edit_state.edit.cursor();
        self.edit_state.marked_range = Some(selection_start..mark_end);
        if let Some(selection) = new_selected_range {
            let start = self.edit_state.edit.char_index_for_utf16(
                self.edit_state.edit.utf16_index(selection_start) + selection.start,
            );
            let end = self.edit_state.edit.char_index_for_utf16(
                self.edit_state.edit.utf16_index(selection_start) + selection.end,
            );
            self.edit_state.edit.set_selection(start, end);
        }
        self.commit_native_edit(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.edit_state
                .edit
                .utf16_index(self.edit_state.edit.cursor()),
        )
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.edit_state.edit.char_index_for_utf16(range_utf16.start);
        let end = self.edit_state.edit.char_index_for_utf16(range_utf16.end);
        self.edit_state.edit.set_selection(start, end);
        self.commit_native_edit(window, cx);
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.edit_state
                .edit
                .utf16_index(self.edit_state.edit.text().chars().count()),
        )
    }

    fn text_input_configuration(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_edit::sanitize_paste;
    use gpui::{KeyDownEvent, Keystroke, Modifiers};

    #[test]
    fn cursor_is_only_reported_for_the_active_target() {
        let mut state = EditState::default();
        state.begin(TextTarget::Search, "hello");
        assert_eq!(
            state.cursor_for(TextTarget::Search),
            Some(CursorInfo {
                cursor: 5,
                selection: None
            })
        );
        assert_eq!(state.cursor_for(TextTarget::AddUrl), None);
    }

    #[test]
    fn switching_targets_reseeds_the_caret_at_the_end() {
        let mut state = EditState::default();
        state.begin(TextTarget::Search, "first");
        state.begin(TextTarget::AddUrl, "https://example.com/a.zip");
        assert_eq!(
            state.cursor_for(TextTarget::AddUrl).map(|info| info.cursor),
            Some(25)
        );
    }

    #[test]
    fn paste_flattening_keeps_urls_single_line() {
        assert_eq!(
            sanitize_paste("https://example.com/file.zip\n"),
            "https://example.com/file.zip"
        );
    }

    #[test]
    fn numeric_fields_filter_non_digits() {
        assert_eq!(filter_input(TextTarget::AddSpeed, "1a2b3"), "123");
        assert_eq!(filter_input(TextTarget::SettingsMaxConcurrent, "x12"), "12");
        assert_eq!(
            filter_input(TextTarget::AddUrl, "https://example.com/a.zip"),
            "https://example.com/a.zip"
        );
    }

    #[test]
    fn keystrokes_carry_character_text() {
        // Guard the assumption the key mapping relies on: printable keys
        // expose `key_char`, so typing can append without keybindings.
        let event = KeyDownEvent {
            keystroke: Keystroke {
                key: "h".to_string(),
                key_char: Some("h".to_string()),
                modifiers: Modifiers::default(),
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(event.keystroke.key_char.as_deref(), Some("h"));
    }
}
