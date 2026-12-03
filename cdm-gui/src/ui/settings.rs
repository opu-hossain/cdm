use crate::config::UiSettings;
use crate::model::UpdateStatus;
use crate::theme::ThemePalette;
use gpui::{
    Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Stateful, Window, div,
    prelude::*, px, relative,
};

use super::editing::{EditResult, EditState, TextTarget};
use super::{RootView, color, colors, dialogs};

#[derive(Clone, Copy)]
enum SettingsField {
    Directory,
    ProxyUrl,
    ProxyUser,
    ProxyPassword,
    UserAgent,
    MaxConcurrent,
    RetryAttempts,
    RetryBase,
    RetryMax,
    MaxSpeed,
    MaxConnections,
    ConnectTimeout,
    TransferTimeout,
    UpdateInterval,
    UpdateBaseUrl,
    UpdatePinnedVersion,
}

impl SettingsField {
    fn target(self) -> TextTarget {
        match self {
            Self::Directory => TextTarget::SettingsDirectory,
            Self::ProxyUrl => TextTarget::SettingsProxyUrl,
            Self::ProxyUser => TextTarget::SettingsProxyUser,
            Self::ProxyPassword => TextTarget::SettingsProxyPassword,
            Self::UserAgent => TextTarget::SettingsUserAgent,
            Self::MaxConcurrent => TextTarget::SettingsMaxConcurrent,
            Self::RetryAttempts => TextTarget::SettingsRetryAttempts,
            Self::RetryBase => TextTarget::SettingsRetryBase,
            Self::RetryMax => TextTarget::SettingsRetryMax,
            Self::MaxSpeed => TextTarget::SettingsMaxSpeed,
            Self::MaxConnections => TextTarget::SettingsMaxConnections,
            Self::ConnectTimeout => TextTarget::SettingsConnectTimeout,
            Self::TransferTimeout => TextTarget::SettingsTransferTimeout,
            Self::UpdateInterval => TextTarget::SettingsUpdateInterval,
            Self::UpdateBaseUrl => TextTarget::SettingsUpdateBaseUrl,
            Self::UpdatePinnedVersion => TextTarget::SettingsUpdatePinnedVersion,
        }
    }

    fn value(self, settings: &UiSettings) -> &str {
        match self {
            Self::Directory => &settings.default_directory,
            Self::ProxyUrl => &settings.proxy_url,
            Self::ProxyUser => &settings.proxy_username,
            Self::ProxyPassword => &settings.proxy_password,
            Self::UserAgent => &settings.user_agent,
            Self::MaxConcurrent => &settings.max_concurrent,
            Self::RetryAttempts => &settings.retry_attempts,
            Self::RetryBase => &settings.retry_base_delay,
            Self::RetryMax => &settings.retry_max_delay,
            Self::MaxSpeed => &settings.max_speed,
            Self::MaxConnections => &settings.max_connections,
            Self::ConnectTimeout => &settings.connect_timeout,
            Self::TransferTimeout => &settings.transfer_timeout,
            Self::UpdateInterval => &settings.update_check_interval,
            Self::UpdateBaseUrl => &settings.update_base_url,
            Self::UpdatePinnedVersion => &settings.update_pinned_version,
        }
    }

    fn set(self, settings: &mut UiSettings, value: String) {
        match self {
            Self::Directory => settings.default_directory = value,
            Self::ProxyUrl => settings.proxy_url = value,
            Self::ProxyUser => settings.proxy_username = value,
            Self::ProxyPassword => settings.proxy_password = value,
            Self::UserAgent => settings.user_agent = value,
            Self::MaxConcurrent => settings.max_concurrent = value,
            Self::RetryAttempts => settings.retry_attempts = value,
            Self::RetryBase => settings.retry_base_delay = value,
            Self::RetryMax => settings.retry_max_delay = value,
            Self::MaxSpeed => settings.max_speed = value,
            Self::MaxConnections => settings.max_connections = value,
            Self::ConnectTimeout => settings.connect_timeout = value,
            Self::TransferTimeout => settings.transfer_timeout = value,
            Self::UpdateInterval => settings.update_check_interval = value,
            Self::UpdateBaseUrl => settings.update_base_url = value,
            Self::UpdatePinnedVersion => settings.update_pinned_version = value,
        }
    }
}

impl RootView {
    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = true;
        self.settings_message = None;
        if self.live {
            if let Some(daemon) = self.daemon.as_mut() {
                match daemon.config_get() {
                    Ok(response) => match crate::config::parse_config_response(&response) {
                        Ok((version, settings)) => {
                            self.settings = settings;
                            self.config_version = version;
                        }
                        Err(error) => self.settings_message = Some(error),
                    },
                    Err(error) => {
                        self.settings_message = Some(format!("Could not load settings: {error}"));
                    }
                }
            } else {
                self.settings_message =
                    Some("The daemon is not connected; showing last loaded settings.".to_string());
            }
        }
        self.refresh_update_status();
        self.saved_theme = self.settings.theme.clone();
        let directory = self.settings.default_directory.clone();
        self.begin_text_edit(TextTarget::SettingsDirectory, &directory);
        window.focus(&self.dialog_focus.settings_directory, cx);
        cx.notify();
    }

    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.settings_message = None;
        // Theme is previewed live while the dialog is open; cancel restores
        // the value that was saved before the dialog loaded.
        self.settings.theme.clone_from(&self.saved_theme);
        cx.notify();
    }

    fn edit_settings_field(
        &mut self,
        field: SettingsField,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let target = field.target();
        let current = field.value(&self.settings).to_string();
        if let EditResult::Changed(value) =
            self.edit_text(target, &current, target.capacity(), event, cx)
        {
            field.set(&mut self.settings, value);
        }
        cx.notify();
    }

    pub(crate) fn cycle_proxy_mode(&mut self, cx: &mut Context<Self>) {
        self.settings.proxy_mode = (self.settings.proxy_mode + 1) % 3;
        cx.notify();
    }

    pub(crate) fn cycle_update_mode(&mut self, cx: &mut Context<Self>) {
        let choices = crate::config_schema::UPDATE_MODE_CHOICES;
        let current = choices
            .iter()
            .position(|choice| *choice == self.settings.update_mode)
            .unwrap_or(0);
        self.settings.update_mode = choices[(current + 1) % choices.len()].to_string();
        cx.notify();
    }

    pub(crate) fn cycle_update_channel(&mut self, cx: &mut Context<Self>) {
        let choices = crate::config_schema::UPDATE_CHANNEL_CHOICES;
        let current = choices
            .iter()
            .position(|choice| *choice == self.settings.update_channel)
            .unwrap_or(0);
        self.settings.update_channel = choices[(current + 1) % choices.len()].to_string();
        cx.notify();
    }

    pub(crate) fn toggle_clipboard_monitor(&mut self, cx: &mut Context<Self>) {
        self.settings.clipboard_monitor = !self.settings.clipboard_monitor;
        cx.notify();
    }

    pub(crate) fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let choices = crate::config_schema::UI_THEME_CHOICES;
        let current = choices
            .iter()
            .position(|choice| *choice == self.settings.theme)
            .unwrap_or(0);
        self.settings.theme = choices[(current + 1) % choices.len()].to_string();
        cx.notify();
    }

    pub(crate) fn save_settings(&mut self, cx: &mut Context<Self>) {
        let config = match self.settings.to_request_config() {
            Ok(config) => config,
            Err(error) => {
                self.settings_message = Some(error);
                cx.notify();
                return;
            }
        };

        let Some(daemon) = self.daemon.as_mut() else {
            self.settings_message = Some(
                "The daemon is not connected; settings were not saved. Try again when it reconnects."
                    .to_string(),
            );
            cx.notify();
            return;
        };
        let request = crate::config::config_request(self.config_version, config);
        match daemon.config_set(&request) {
            Ok(response) => match crate::config::parse_config_response(&response) {
                Ok((version, settings)) => {
                    self.config_version = version;
                    self.settings = settings;
                    self.saved_theme.clone_from(&self.settings.theme);
                    self.model.default_folder = self.settings.default_directory.clone();
                    // `draw_settings()` adopts the saved directory for the
                    // next Add and clears the explicit-folder flag.
                    let add = &mut self.model.downloads.dialogs.add;
                    add.folder = self.settings.default_directory.clone();
                    add.folder_explicit = false;
                    self.settings_open = false;
                    self.settings_message = None;
                }
                Err(error) => self.settings_message = Some(error),
            },
            Err(error) => {
                self.settings_message = Some(format!("Could not save settings: {error}"));
            }
        }
        cx.notify();
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dialog(
    settings: &UiSettings,
    open: bool,
    message: Option<&str>,
    update: Option<&UpdateStatus>,
    focus: &dialogs::DialogFocus,
    edit: &EditState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Option<Stateful<Div>> {
    if !open {
        return None;
    }
    let palette = colors();
    let max_concurrent_label = crate::config::field_label("downloads.max_concurrent");
    let max_connections_label =
        crate::config::field_label("downloads.max_connections_per_download");
    let connect_timeout_label = crate::config::field_label("timeouts.connect_sec");
    let transfer_timeout_label = crate::config::field_label("timeouts.transfer_sec");
    let user_agent_label = crate::config::field_label("downloads.user_agent");
    let retry_attempts_label = crate::config::field_label("retry.max_attempts");
    let retry_base_label = crate::config::field_label("retry.base_delay_sec");
    let retry_max_label = crate::config::field_label("retry.max_delay_sec");
    let max_speed_label = crate::config::field_label("throttle.max_speed_bytes_per_sec");
    let new_download_hint = crate::config::apply_hint("downloads.max_connections_per_download");
    let body = div()
        .id("settings-fields")
        .flex()
        .flex_col()
        .gap(px(10.))
        .flex_1()
        .min_h(px(0.))
        .px(px(20.))
        .py(px(16.))
        .overflow_y_scroll()
        .child(section("General", palette))
        .child(field_label("Theme", palette))
        .child(settings_button(
            "settings-theme",
            theme_label(&settings.theme),
            false,
            palette,
            cx,
            |this, cx| this.cycle_theme(cx),
        ))
        .child(caption(
            "System follows the desktop light or dark preference.",
            palette,
        ))
        .child(field_label("Monitor clipboard for URLs", palette))
        .child(settings_button(
            "settings-clipboard",
            if settings.clipboard_monitor {
                "On"
            } else {
                "Off"
            },
            false,
            palette,
            cx,
            |this, cx| this.toggle_clipboard_monitor(cx),
        ))
        .child(directory_setting(
            settings,
            &focus.settings_directory,
            edit,
            window,
            cx,
        ))
        .when_some(
            crate::config::apply_hint("downloads.default_directory"),
            |element, hint| element.child(caption(hint, palette)),
        )
        .child(text_setting(
            "settings-max-concurrent",
            &max_concurrent_label,
            SettingsField::MaxConcurrent,
            &settings.max_concurrent,
            "3",
            &focus.settings_max_concurrent,
            edit,
            window,
            cx,
        ))
        .child(section("Updates", palette))
        .child(field_label("Mode", palette))
        .child(settings_button(
            "settings-update-mode",
            update_mode_label(&settings.update_mode),
            false,
            palette,
            cx,
            |this, cx| this.cycle_update_mode(cx),
        ))
        .child(field_label("Channel", palette))
        .child(settings_button(
            "settings-update-channel",
            update_channel_label(&settings.update_channel),
            false,
            palette,
            cx,
            |this, cx| this.cycle_update_channel(cx),
        ))
        .child(text_setting(
            "settings-update-interval",
            &crate::config::field_label("update.check_interval_hours"),
            SettingsField::UpdateInterval,
            &settings.update_check_interval,
            "24",
            &focus.settings_update_interval,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-update-base-url",
            &crate::config::field_label("update.base_url"),
            SettingsField::UpdateBaseUrl,
            &settings.update_base_url,
            "https://github.com/.../update-stable.json",
            &focus.settings_update_base_url,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-update-pinned",
            &crate::config::field_label("update.pinned_version"),
            SettingsField::UpdatePinnedVersion,
            &settings.update_pinned_version,
            "0.4.0",
            &focus.settings_update_pinned_version,
            edit,
            window,
            cx,
        ))
        .child(caption(&update_summary(update), palette))
        .child(settings_button(
            "settings-update-check",
            "Check now",
            false,
            palette,
            cx,
            |this, cx| this.check_for_updates(true, cx),
        ))
        .child(section("Connections", palette))
        .child(text_setting(
            "settings-max-connections",
            &max_connections_label,
            SettingsField::MaxConnections,
            &settings.max_connections,
            "8",
            &focus.settings_max_connections,
            edit,
            window,
            cx,
        ))
        .when_some(new_download_hint, |element, hint| {
            element.child(caption(hint, palette))
        })
        .child(text_setting(
            "settings-connect-timeout",
            &connect_timeout_label,
            SettingsField::ConnectTimeout,
            &settings.connect_timeout,
            "10",
            &focus.settings_connect_timeout,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-transfer-timeout",
            &transfer_timeout_label,
            SettingsField::TransferTimeout,
            &settings.transfer_timeout,
            "30",
            &focus.settings_transfer_timeout,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-user-agent",
            &user_agent_label,
            SettingsField::UserAgent,
            &settings.user_agent,
            "cdm/0.1",
            &focus.settings_user_agent,
            edit,
            window,
            cx,
        ))
        .child(section("Retries", palette))
        .child(text_setting(
            "settings-retry-attempts",
            &retry_attempts_label,
            SettingsField::RetryAttempts,
            &settings.retry_attempts,
            "5",
            &focus.settings_retry_attempts,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-retry-base",
            &retry_base_label,
            SettingsField::RetryBase,
            &settings.retry_base_delay,
            "2",
            &focus.settings_retry_base,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-retry-max",
            &retry_max_label,
            SettingsField::RetryMax,
            &settings.retry_max_delay,
            "60",
            &focus.settings_retry_max,
            edit,
            window,
            cx,
        ))
        .child(section("Bandwidth", palette))
        .child(text_setting(
            "settings-max-speed",
            &max_speed_label,
            SettingsField::MaxSpeed,
            &settings.max_speed,
            "0",
            &focus.settings_max_speed,
            edit,
            window,
            cx,
        ))
        .child(caption("0 disables the limit entirely.", palette))
        .child(section("Proxy", palette))
        .child(field_label("Mode", palette))
        .child(settings_button(
            "settings-proxy-mode",
            proxy_mode_label(settings.proxy_mode),
            false,
            palette,
            cx,
            |this, cx| this.cycle_proxy_mode(cx),
        ))
        .child(text_setting(
            "settings-proxy-url",
            "Proxy URL",
            SettingsField::ProxyUrl,
            &settings.proxy_url,
            "http://proxy.example:8080",
            &focus.settings_proxy_url,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-proxy-user",
            "Username",
            SettingsField::ProxyUser,
            &settings.proxy_username,
            "",
            &focus.settings_proxy_user,
            edit,
            window,
            cx,
        ))
        .child(text_setting(
            "settings-proxy-password",
            "Password",
            SettingsField::ProxyPassword,
            &settings.proxy_password,
            "",
            &focus.settings_proxy_password,
            edit,
            window,
            cx,
        ))
        .child(caption(
            if settings.has_stored_password {
                "A password is stored. Leave this field empty to keep it."
            } else {
                "Stored by the daemon; only sent when you type a new value."
            },
            palette,
        ))
        .child(caption(
            "Saving asks the daemon to validate, write config.toml atomically, and apply it.",
            palette,
        ));

    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .border_t_1()
        .border_color(color(palette.border))
        .child(div().flex_1())
        .child(settings_button(
            "settings-cancel",
            "Cancel",
            false,
            palette,
            cx,
            |this, cx| {
                this.close_settings(cx);
            },
        ))
        .child(settings_button(
            "settings-save",
            "Save settings",
            true,
            palette,
            cx,
            |this, cx| {
                this.save_settings(cx);
            },
        ));

    Some(
        div()
            .id("settings-overlay")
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
                    this.close_settings(cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("settings-dialog")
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
                    .child(dialog_header(palette, cx))
                    .child(body)
                    .child(settings_message(message, palette))
                    .child(footer),
            ),
    )
}

#[allow(clippy::too_many_arguments)]
fn directory_setting(
    settings: &UiSettings,
    focus: &FocusHandle,
    edit: &EditState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Div {
    let palette = colors();
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(field_label(
            &crate::config::field_label("downloads.default_directory"),
            palette,
        ))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    dialogs::text_input(
                        "settings-directory",
                        TextTarget::SettingsDirectory,
                        &settings.default_directory,
                        "/home/user/Downloads",
                        focus,
                        edit,
                        window,
                        move |this, event, cx| {
                            this.edit_settings_field(SettingsField::Directory, event, cx)
                        },
                        cx,
                    )
                    .flex_1()
                    .min_w(px(0.)),
                )
                .child(browse_button(cx)),
        )
}

fn browse_button(cx: &mut Context<RootView>) -> Stateful<Div> {
    let palette = colors();
    div()
        .id("settings-browse")
        .h(px(34.))
        .px(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(color(palette.surface2))
        .text_color(color(palette.text))
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|style| style.bg(color(palette.border)))
        .on_click(cx.listener(|this, _, window, cx| {
            this.pick_settings_directory(window, cx);
        }))
        .debug_selector(|| "settings-browse".to_string())
        .child("Browse")
}

#[allow(clippy::too_many_arguments)]
fn text_setting(
    id: &'static str,
    label: &str,
    field: SettingsField,
    value: &str,
    placeholder: &str,
    focus: &FocusHandle,
    edit: &EditState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> Div {
    dialogs::text_field(
        id,
        field.target(),
        label,
        value,
        placeholder,
        focus,
        edit,
        window,
        move |this, event, cx| this.edit_settings_field(field, event, cx),
        cx,
    )
}

fn dialog_header(palette: &ThemePalette, cx: &mut Context<RootView>) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(48.))
        .px(px(18.))
        .border_b_1()
        .border_color(color(palette.border))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .child("Settings"),
        )
        .child(
            div()
                .id("settings-close")
                .ml_auto()
                .w(px(26.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .text_size(px(16.))
                .text_color(color(palette.muted))
                .cursor_pointer()
                .debug_selector(|| "settings-close".to_string())
                .hover(|style| {
                    style
                        .bg(color(palette.surface2))
                        .text_color(color(palette.text))
                })
                .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)))
                .child("×"),
        )
}

fn section(label: &'static str, palette: &ThemePalette) -> Div {
    div()
        .pt(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(color(palette.muted))
        .child(label.to_uppercase())
}

fn caption(label: &str, palette: &ThemePalette) -> Div {
    div()
        .text_size(px(11.))
        .text_color(color(palette.muted))
        .child(label.to_owned())
}

fn field_label(label: &str, palette: &ThemePalette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(color(palette.text))
        .child(label.to_owned())
}

fn theme_label(theme: &str) -> &'static str {
    match theme {
        "light" => "Light",
        "dark" => "Dark",
        _ => "System",
    }
}

fn proxy_mode_label(mode: u8) -> &'static str {
    match mode {
        1 => "HTTP proxy",
        2 => "SOCKS5 proxy",
        _ => "No proxy",
    }
}

fn update_mode_label(mode: &str) -> &'static str {
    match mode {
        "download" => "Download in background",
        "auto" => "Install automatically",
        "off" => "Off",
        _ => "Notify only",
    }
}

fn update_channel_label(channel: &str) -> &'static str {
    match channel {
        "rc" => "Release candidates",
        _ => "Stable",
    }
}

fn update_summary(update: Option<&UpdateStatus>) -> String {
    match update {
        Some(status) => format!(
            "Last check: {} — {} {}",
            crate::model::format_epoch_utc(status.last_check),
            status.banner_text(),
            status.guidance()
        ),
        None => "No update status from the daemon yet.".to_string(),
    }
}

fn settings_message(message: Option<&str>, palette: &ThemePalette) -> Div {
    div()
        .min_h(px(24.))
        .px(px(20.))
        .pb(px(4.))
        .text_size(px(11.))
        .text_color(if message.is_some() {
            color(palette.amber)
        } else {
            color(palette.muted)
        })
        .child(message.unwrap_or("").to_string())
}

fn settings_button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    palette: &ThemePalette,
    cx: &mut Context<RootView>,
    action: impl Fn(&mut RootView, &mut Context<RootView>) + 'static,
) -> Stateful<Div> {
    let background = if primary {
        palette.accent
    } else {
        palette.surface2
    };
    let foreground = if primary { palette.bg } else { palette.text };
    div()
        .id(id)
        .h(px(34.))
        .min_w(px(88.))
        .px(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(color(background))
        .text_color(color(foreground))
        .text_size(px(12.))
        .when(primary, |element| element.font_weight(FontWeight::BOLD))
        .cursor_pointer()
        .hover(|style| style.bg(color(palette.border)))
        .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
        .debug_selector(move || id.to_string())
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ClipboardItem, Modifiers, TestAppContext};

    #[gpui::test]
    fn settings_fields_accept_typing_and_paste(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-settings")
            .expect("settings button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert!(cx.debug_bounds("settings-max-concurrent").is_some());
        assert!(cx.debug_bounds("settings-proxy-user").is_some());
        assert!(cx.debug_bounds("settings-proxy-password").is_some());
        assert!(cx.debug_bounds("settings-browse").is_some());

        let field = cx
            .debug_bounds("settings-max-concurrent")
            .expect("numeric field is rendered");
        cx.simulate_click(field.center(), Modifiers::none());
        cx.write_to_clipboard(ClipboardItem::new_string("12".to_string()));
        cx.simulate_keystrokes("ctrl-v");

        assert_eq!(
            view.read_with(cx, |view, _| view.settings.max_concurrent.clone()),
            "312"
        );
    }

    #[gpui::test]
    fn close_button_dismisses_settings(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-settings")
            .expect("settings button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let close = cx
            .debug_bounds("settings-close")
            .expect("close button is rendered");
        cx.simulate_click(close.center(), Modifiers::none());
        assert!(!view.read_with(cx, |view, _| view.settings_open));
    }

    #[gpui::test]
    fn clipboard_toggle_flips_the_saved_value(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-settings")
            .expect("settings button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let toggle = cx
            .debug_bounds("settings-clipboard")
            .expect("clipboard toggle is rendered");
        let before = view.read_with(cx, |view, _| view.settings.clipboard_monitor);
        cx.simulate_click(toggle.center(), Modifiers::none());
        assert_eq!(
            view.read_with(cx, |view, _| view.settings.clipboard_monitor),
            !before
        );
    }

    #[gpui::test]
    fn theme_button_cycles_and_cancel_restores(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-settings")
            .expect("settings button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert_eq!(
            view.read_with(cx, |view, _| view.settings.theme.clone()),
            "system"
        );
        let theme = cx
            .debug_bounds("settings-theme")
            .expect("theme button is rendered");
        cx.simulate_click(theme.center(), Modifiers::none());
        assert_eq!(
            view.read_with(cx, |view, _| view.settings.theme.clone()),
            "light"
        );
        cx.simulate_click(theme.center(), Modifiers::none());
        assert_eq!(
            view.read_with(cx, |view, _| view.settings.theme.clone()),
            "dark"
        );

        cx.update(|window, cx| window.draw(cx).clear(cx));
        let cancel = cx
            .debug_bounds("settings-cancel")
            .expect("cancel is rendered");
        cx.simulate_click(cancel.center(), Modifiers::none());
        let (open, theme) = view.read_with(cx, |view, _| {
            (view.settings_open, view.settings.theme.clone())
        });
        assert!(!open);
        assert_eq!(theme, "system");
    }

    #[gpui::test]
    fn updates_section_exposes_mode_channel_and_manual_check(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| RootView::new(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx
            .debug_bounds("action-settings")
            .expect("settings button is rendered");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert!(cx.debug_bounds("settings-update-mode").is_some());
        assert!(cx.debug_bounds("settings-update-channel").is_some());
        assert!(cx.debug_bounds("settings-update-interval").is_some());
        assert!(cx.debug_bounds("settings-update-check").is_some());

        let mode = cx
            .debug_bounds("settings-update-mode")
            .expect("update mode button is rendered");
        let before = view.read_with(cx, |view, _| view.settings.update_mode.clone());
        cx.simulate_click(mode.center(), Modifiers::none());
        let after = view.read_with(cx, |view, _| view.settings.update_mode.clone());
        assert_ne!(before, after);
    }
}
