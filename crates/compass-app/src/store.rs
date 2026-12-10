//! The loaded `compass.toml`, shared by the views that read or change it.

use std::path::{Path, PathBuf};

use compass_core::settings::{Install, Launcher, Settings};
use gpui_kit::{AppContext as _, Context, EventEmitter, Task};
use tokio::sync::oneshot;
use tracing::warn;

/// A save that failed. The reason is in the log.
pub(crate) struct SaveFailed;

pub(crate) struct SettingsStore {
    data_dir: PathBuf,
    path: PathBuf,
    settings: Settings,
    /// True once the write landed.
    saving: Option<Task<bool>>,
}

impl EventEmitter<SaveFailed> for SettingsStore {}

impl SettingsStore {
    pub(crate) fn new(data_dir: PathBuf, path: PathBuf, settings: Settings) -> Self {
        Self { data_dir, path, settings, saving: None }
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Applies `change`, tells the observers, then writes the file off the UI thread.
    pub(crate) fn update_launcher(
        &mut self,
        change: impl FnOnce(&mut Launcher),
        cx: &mut Context<'_, Self>,
    ) {
        change(&mut self.settings.launcher);
        cx.notify();
        self.save(cx);
    }

    /// Applies `change` to the install list, tells the observers, then saves.
    pub(crate) fn update_installs(
        &mut self,
        change: impl FnOnce(&mut Vec<Install>),
        cx: &mut Context<'_, Self>,
    ) {
        change(&mut self.settings.installs);
        cx.notify();
        self.save(cx);
    }

    /// Applies `change` to the whole settings, tells the observers, then saves.
    pub(crate) fn update_settings(
        &mut self,
        change: impl FnOnce(&mut Settings),
        cx: &mut Context<'_, Self>,
    ) {
        change(&mut self.settings);
        cx.notify();
        self.save(cx);
    }

    /// The write still running, for the app to wait on when it quits.
    pub(crate) fn finish_saving(&mut self, cx: &mut Context<'_, Self>) -> Task<()> {
        let saving = self.saving.take();
        cx.spawn(async move |_, _| {
            if let Some(saving) = saving {
                saving.await;
            }
        })
    }

    /// Whether the latest write lands, leaving it queued for the writes after it.
    pub(crate) fn saved(&mut self, cx: &mut Context<'_, Self>) -> Task<bool> {
        let Some(saving) = self.saving.take() else {
            return Task::ready(true);
        };

        let (landed, outcome) = oneshot::channel();
        self.saving = Some(cx.spawn(async move |_, _| {
            let saved = saving.await;
            landed.send(saved).ok();
            saved
        }));

        cx.spawn(async move |_, _| outcome.await.unwrap_or(false))
    }

    /// Queues a write behind the one before it, so an older copy never lands last.
    fn save(&mut self, cx: &mut Context<'_, Self>) {
        let previous = self.saving.take();
        let settings = self.settings.clone();
        let path = self.path.clone();

        self.saving = Some(cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }

            let saved = cx
                .background_spawn(async move { settings.save(&path) })
                .await;
            if let Err(error) = &saved {
                warn!("couldn't save the launcher settings: {error}");
                this.update(cx, |_, cx| cx.emit(SaveFailed)).ok();
            }

            saved.is_ok()
        }));
    }
}
