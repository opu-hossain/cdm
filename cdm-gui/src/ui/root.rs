use std::time::{Duration, Instant};

use crate::daemon::{DaemonClient, DaemonEvent, REFRESH_INTERVAL};
use crate::ipc::LIST_PAGE_MAX;
use crate::model::{AppModel, Category, DownloadRow, Status, default_download_folder};
use crate::theme::ThemeId;
use gpui::{
    ClipboardItem, Context, FocusHandle, PathPromptOptions, Render, Window, div, prelude::*, px,
};

use super::editing::{EditState, TextTarget};
use super::menu::{self, RowMenu};
use super::{
    FONT_FAMILY, appearance_is_dark, color, colors, dialogs, set_active_theme, settings, sidebar,
    table, toolbar,
};

/// Fast poll cadence for listener events; snapshots refresh less often.
const EVENT_POLL_INTERVAL: Duration = Duration::from_millis(120);

/// Root view: owns the app model, daemon client, search focus, and modal state.
pub struct RootView {
    pub(crate) model: AppModel,
    pub(crate) daemon: Option<DaemonClient>,
    pub(crate) search_focus: FocusHandle,
    pub(crate) dialog_focus: dialogs::DialogFocus,
    pub(crate) dialog_error: Option<String>,
    pub(crate) settings: crate::config::UiSettings,
    /// Version of the settings snapshot last seen from the daemon; sent back
    /// with saves so a concurrent edit is rejected instead of overwritten.
    pub(crate) config_version: u64,
    pub(crate) settings_open: bool,
    pub(crate) settings_message: Option<String>,
    /// Theme saved before the dialog opened, so Cancel restores the live look
    /// instead of keeping an unsaved preview.
    pub(crate) saved_theme: String,
    pub(crate) browser_confirm: Option<dialogs::BrowserConfirmState>,
    /// Caret/selection for the field that currently has keyboard focus.
    pub(crate) edit_state: EditState,
    /// The open row context menu, if any.
    pub(crate) menu: Option<RowMenu>,
    /// Download targeted by the delete-file confirmation.
    pub(crate) delete_confirm_id: Option<u32>,
    /// Persisted request options for the open details dialog, when fetched.
    pub(crate) details: Option<crate::ipc::DownloadDetails>,
    /// Whether this process should talk to a real daemon. Tests run from a
    /// mock model so they never touch the socket.
    pub(crate) live: bool,
    /// Latest version whose update banner the user dismissed.
    pub(crate) update_banner_dismissed: Option<String>,
}

impl RootView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let live = !cfg!(test);
        let (mut model, mut daemon) = if live {
            connect_live()
        } else {
            (AppModel::mock(), None)
        };
        let mut settings = crate::config::UiSettings::default();
        let mut config_version = 0;
        if let Some(client) = daemon.as_mut()
            && let Ok(response) = client.config_get()
            && let Ok((version, loaded)) = crate::config::parse_config_response(&response)
        {
            settings = loaded;
            config_version = version;
        }
        model.default_folder = settings.default_directory.clone();
        let saved_theme = settings.theme.clone();
        tracing::info!(
            version = env!("CDM_VERSION"),
            daemon_connected = daemon.is_some(),
            "cdm-gui started"
        );
        if daemon.is_none() {
            tracing::warn!("startup could not connect to the daemon; retrying in the background");
        }
        let mut view = Self {
            model,
            daemon,
            search_focus: cx.focus_handle(),
            dialog_focus: dialogs::DialogFocus::new(cx),
            dialog_error: None,
            settings,
            config_version,
            settings_open: false,
            settings_message: None,
            saved_theme,
            browser_confirm: None,
            edit_state: EditState::default(),
            menu: None,
            delete_confirm_id: None,
            details: None,
            live,
            update_banner_dismissed: None,
        };
        if view.live {
            view.refresh_update_status();
            view.start_sync(cx);
        }
        view
    }

    /// Adopt a daemon update status object.
    pub(crate) fn adopt_update_status(&mut self, value: &serde_json::Value) {
        if let Some(status) = crate::model::UpdateStatus::from_json(value) {
            self.model.update = Some(status);
        }
    }

    /// Query the daemon's current update status (no network request).
    pub(crate) fn refresh_update_status(&mut self) {
        let result = self.daemon.as_mut().map(|daemon| daemon.update_status());
        if let Some(Ok(value)) = result {
            self.adopt_update_status(&value);
        }
    }

    /// Ask the daemon to run an update check. The GUI never touches the
    /// network itself; the daemon owns policy and the manifest fetch.
    pub(crate) fn check_for_updates(&mut self, force: bool, cx: &mut Context<Self>) {
        let result = self
            .daemon
            .as_mut()
            .map(|daemon| daemon.update_check(force));
        match result {
            Some(Ok(value)) => {
                self.adopt_update_status(&value);
                let message = self
                    .model
                    .update
                    .as_ref()
                    .map(crate::model::UpdateStatus::banner_text)
                    .unwrap_or_else(|| "The update check did not return a status.".to_string());
                self.settings_message = Some(message);
            }
            Some(Err(error)) => {
                self.settings_message = Some(format!("Could not check for updates: {error}"));
            }
            None => {
                self.settings_message =
                    Some("The daemon is not connected; try again when it reconnects.".to_string());
            }
        }
        cx.notify();
    }

    /// Hide the update banner for the current latest version.
    pub(crate) fn dismiss_update_banner(&mut self, cx: &mut Context<Self>) {
        if let Some(status) = self.model.update.as_ref()
            && !status.latest_version.is_empty()
        {
            self.update_banner_dismissed = Some(status.latest_version.clone());
        }
        cx.notify();
    }

    /// Poll the listener and refresh the snapshot on the daemon's 2 s cadence.
    /// Also retries the command connection while it is down, so a GUI started
    /// before the daemon recovers without a restart.
    fn start_sync(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut last_refresh = Instant::now();
            loop {
                cx.background_executor().timer(EVENT_POLL_INTERVAL).await;
                let scheduled = last_refresh.elapsed() >= REFRESH_INTERVAL;
                if scheduled {
                    last_refresh = Instant::now();
                }
                let result = this.update(cx, |this, cx| {
                    if scheduled && this.daemon.is_none() {
                        this.try_connect();
                    }
                    let (repaint, refresh) = this.pump_events();
                    if scheduled || refresh {
                        this.refresh_snapshot();
                    }
                    if scheduled || repaint || refresh {
                        cx.notify();
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reconnect the command socket after a failed startup. Startup already
    /// attempted to spawn a daemon; retrying that here would launch a new
    /// process every poll interval if the daemon cannot start.
    fn try_connect(&mut self) {
        let Ok(mut daemon) = DaemonClient::connect() else {
            return;
        };
        if let Ok(response) = daemon.config_get()
            && let Ok((version, settings)) = crate::config::parse_config_response(&response)
        {
            self.settings = settings;
            self.config_version = version;
        }
        self.model.default_folder = self.settings.default_directory.clone();
        if let Ok(page) = daemon.page(0, LIST_PAGE_MAX) {
            let rows = page
                .rows
                .iter()
                .map(|record| DownloadRow::from_record(record, record.category_id))
                .collect::<Vec<_>>();
            self.model.downloads.apply_snapshot(rows);
        }
        if let Ok(records) = daemon.categories() {
            let categories = records
                .iter()
                .map(Category::from_record)
                .collect::<Vec<_>>();
            self.model.downloads.apply_categories(categories);
        }
        self.model.downloads.sync_selection();
        self.model.connected = true;
        self.daemon = Some(daemon);
        self.refresh_update_status();
    }

    /// Apply queued listener events. Returns `(repaint, refresh)`: whether the
    /// view changed, and whether the snapshot must be reloaded from the daemon.
    fn pump_events(&mut self) -> (bool, bool) {
        let mut events = Vec::new();
        if let Some(daemon) = self.daemon.as_ref() {
            while let Some(event) = daemon.try_recv() {
                events.push(event);
            }
        }

        let mut repaint = false;
        let mut refresh = false;
        for event in events {
            repaint = true;
            match event {
                DaemonEvent::Connected => {
                    self.model.connected = true;
                    refresh = true;
                }
                DaemonEvent::Disconnected => self.model.connected = false,
                DaemonEvent::Status {
                    id,
                    status,
                    progress,
                } => {
                    self.model
                        .downloads
                        .apply_status_update(id, status.as_deref(), progress);
                    refresh |= id == 0;
                }
                DaemonEvent::Progress(progress) => {
                    self.model.downloads.apply_progress_v2(&progress);
                }
                DaemonEvent::HistoryChanged => refresh = true,
                DaemonEvent::Removed(id) => {
                    self.model.downloads.remove_row(id);
                    if self.menu.is_some_and(|menu| menu.row_id == id) {
                        self.menu = None;
                    }
                }
                DaemonEvent::CategoriesChanged => {
                    self.refresh_categories();
                    refresh = true;
                }
                DaemonEvent::ConfigChanged(value) => {
                    // Do not clobber fields the user is editing; a save from
                    // this dialog will then hit the daemon's version check.
                    if !self.settings_open
                        && let Ok((version, settings)) =
                            crate::config::parse_config_response(&value)
                    {
                        self.settings = settings;
                        self.config_version = version;
                        self.model.default_folder = self.settings.default_directory.clone();
                    }
                    self.refresh_update_status();
                }
                DaemonEvent::UpdateAvailable(value) => {
                    self.adopt_update_status(&value);
                }
                // Queue management is not part of the GPUI client yet; the Add
                // dialog therefore always targets the daemon's default queue.
                DaemonEvent::QueuesChanged => {}
            }
        }
        self.model.downloads.sync_selection();
        (repaint, refresh)
    }

    /// Replace the download list with a fresh daemon snapshot.
    fn refresh_snapshot(&mut self) {
        let result = self
            .daemon
            .as_mut()
            .map(|daemon| daemon.page(0, LIST_PAGE_MAX));
        match result {
            Some(Ok(page)) => {
                let rows = page
                    .rows
                    .iter()
                    .map(|record| DownloadRow::from_record(record, record.category_id))
                    .collect::<Vec<_>>();
                self.model.downloads.apply_snapshot(rows);
                self.model.downloads.sync_selection();
                self.model.connected = true;
                if self
                    .menu
                    .as_ref()
                    .is_some_and(|menu| self.model.downloads.row(menu.row_id).is_none())
                {
                    self.menu = None;
                }
            }
            Some(Err(_)) => self.model.connected = false,
            None => {}
        }
        if self.model.update.is_none() {
            self.refresh_update_status();
        }
    }

    /// Reload the category table after `CATS_CHANGED`.
    fn refresh_categories(&mut self) {
        let result = self.daemon.as_mut().map(|daemon| daemon.categories());
        if let Some(Ok(records)) = result {
            let categories = records
                .iter()
                .map(Category::from_record)
                .collect::<Vec<_>>();
            self.model.downloads.apply_categories(categories);
        }
    }

    /// Pause through the daemon; with no daemon (preview/tests) update the row
    /// locally so the mock UI stays interactive.
    pub(crate) fn pause_download(&mut self, id: u32) {
        if command_applies(self.daemon.as_mut().map(|daemon| daemon.pause(id))) {
            self.model.downloads.apply_optimistic(id, Status::Paused);
        }
        self.model.downloads.sync_selection();
    }

    /// Resume through the daemon.
    pub(crate) fn resume_download(&mut self, id: u32) {
        if command_applies(self.daemon.as_mut().map(|daemon| daemon.resume(id))) {
            self.model.downloads.apply_optimistic(id, Status::Active);
        }
        self.model.downloads.sync_selection();
    }

    /// Cancel through the daemon.
    pub(crate) fn cancel_download(&mut self, id: u32) {
        if command_applies(self.daemon.as_mut().map(|daemon| daemon.cancel(id))) {
            self.model.downloads.apply_optimistic(id, Status::Canceled);
        }
        self.model.downloads.sync_selection();
    }

    /// Fetch the request options the details dialog shows. Missing daemon or a
    /// failed request simply leaves the row-only view in place.
    pub(crate) fn load_details(&mut self, id: u32) {
        self.details = self
            .daemon
            .as_mut()
            .and_then(|daemon| daemon.details(id).ok().flatten());
    }

    /// Copy support diagnostics: version, connection state, log location, and
    /// the tail of this process's log. No download URLs or settings values.
    pub(crate) fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let text = crate::logging::diagnostics(
            self.daemon.is_some() && self.model.connected,
            self.config_version,
            self.model.downloads.rows().len(),
        );
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        tracing::info!("diagnostics copied to clipboard");
    }

    /// Closes whatever overlay is on top: a modal first, then the row menu.
    /// Mirrors the C UI, which closes every modal on Escape.
    pub(crate) fn dismiss_overlay(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings(cx);
            return;
        }
        if self.browser_confirm.is_some() {
            self.close_browser_confirm(cx);
            return;
        }
        if self.model.downloads.dialogs.active.is_some() {
            self.model.downloads.dialogs.close();
            self.model.downloads.dialogs.details_id = None;
            self.delete_confirm_id = None;
            self.details = None;
            self.dialog_error = None;
            cx.notify();
            return;
        }
        if self.menu.is_some() {
            self.close_row_menu(cx);
        }
    }

    /// Open the platform folder picker and hand the chosen path to `on_pick`.
    fn pick_folder(
        &mut self,
        prompt: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_pick: impl Fn(&mut Self, String) + 'static,
    ) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        let view = cx.entity();
        window
            .spawn(cx, async move |cx| {
                let Ok(Ok(Some(paths))) = receiver.await else {
                    return;
                };
                let Some(path) = paths
                    .into_iter()
                    .next()
                    .and_then(|path| path.to_str().map(str::to_string))
                else {
                    return;
                };
                view.update(cx, |this, cx| {
                    on_pick(this, path);
                    cx.notify();
                });
            })
            .detach();
    }

    /// Pick the Add-download destination folder.
    pub(crate) fn pick_add_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_folder("Choose download folder", window, cx, |this, path| {
            let add = &mut this.model.downloads.dialogs.add;
            add.folder = path.clone();
            add.folder_explicit = true;
            this.begin_text_edit(TextTarget::AddFolder, &path);
        });
    }

    /// Pick the default download directory in Settings.
    pub(crate) fn pick_settings_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_folder(
            "Choose default download directory",
            window,
            cx,
            |this, path| {
                this.settings.default_directory = path.clone();
                this.begin_text_edit(TextTarget::SettingsDirectory, &path);
            },
        );
    }
}

/// A command "applies" when the daemon accepted it, or when there is no daemon
/// and the optimistic preview should stand in for it.
pub(super) fn command_applies(result: Option<crate::ipc::Result<crate::ipc::IpcResult>>) -> bool {
    match result {
        Some(Ok(result)) => result.is_ok(),
        Some(Err(_)) => false,
        None => true,
    }
}

/// Build the initial model from the live daemon. When no daemon answers the
/// model is empty and marked disconnected; the sync loop retries the socket.
fn connect_live() -> (AppModel, Option<DaemonClient>) {
    let mut app = AppModel {
        default_folder: default_download_folder(),
        ..AppModel::default()
    };
    match DaemonClient::connect_or_start() {
        Ok(mut daemon) => {
            if let Ok(page) = daemon.page(0, LIST_PAGE_MAX) {
                let rows = page
                    .rows
                    .iter()
                    .map(|record| DownloadRow::from_record(record, record.category_id))
                    .collect::<Vec<_>>();
                app.downloads.apply_snapshot(rows);
            }
            if let Ok(records) = daemon.categories() {
                let categories = records
                    .iter()
                    .map(Category::from_record)
                    .collect::<Vec<_>>();
                app.downloads.apply_categories(categories);
            }
            app.connected = true;
            (app, Some(daemon))
        }
        Err(error) => {
            tracing::warn!("could not connect to the daemon: {error}");
            app.connected = false;
            (app, None)
        }
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let system_is_dark = appearance_is_dark(window.appearance());
        let theme = ThemeId::from_text(&self.settings.theme).resolved(system_is_dark);
        set_active_theme(theme);
        let palette = colors();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(palette.bg))
            .text_color(color(palette.text))
            .font_family(FONT_FAMILY)
            .text_size(px(13.))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.dismiss_overlay(cx);
                }
            }))
            .child(toolbar::topbar(
                &self.model,
                &self.search_focus,
                &self.edit_state,
                window,
                cx,
            ))
            .children(super::update::update_banner(
                &self.model,
                self.update_banner_dismissed.as_deref(),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(sidebar::sidebar(&self.model, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(toolbar::actionbar(&self.model, cx))
                            .child(table::table(&self.model, cx)),
                    ),
            )
            .children(dialogs::add_download_dialog(
                &self.model,
                &self.dialog_focus,
                &self.edit_state,
                self.dialog_error.as_deref(),
                window,
                cx,
            ))
            .children(dialogs::browser_confirm_dialog(
                self.browser_confirm.as_ref(),
                &self.dialog_focus,
                &self.edit_state,
                window,
                cx,
            ))
            .children(dialogs::details_dialog(
                &self.model,
                self.details.as_ref(),
                &self.dialog_focus,
                cx,
            ))
            .children(dialogs::delete_confirm_dialog(
                &self.model,
                &self.dialog_focus,
                cx,
            ))
            .children(settings::dialog(
                &self.settings,
                self.settings_open,
                self.settings_message.as_deref(),
                self.model.update.as_ref(),
                &self.dialog_focus,
                &self.edit_state,
                window,
                cx,
            ))
            .children(menu::row_menu(&self.model, self.menu.as_ref(), window, cx))
    }
}
