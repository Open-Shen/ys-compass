//! The loaded `compass.toml`, shared by the views that read or change it.

use std::path::{Path, PathBuf};

use compass_core::settings::{Install, Launcher, Settings};
use gpui_kit::{AppContext as _, Context, EventEmitter, Task};
use tracing::warn;

/// A save that failed. The reason is in the log.
pub(crate) struct SaveFailed;

pub(crate) struct SettingsStore {
    data_dir: PathBuf,
    path: PathBuf,
    settings: Settings,
    saving: Option<Task<()>>,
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
    pub(crate) fn finish_saving(&mut self, _: &mut Context<'_, Self>) -> Task<()> {
        self.saving.take().unwrap_or_else(|| Task::ready(()))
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
            if let Err(error) = saved {
                warn!("couldn't save the launcher settings: {error}");
                this.update(cx, |_, cx| cx.emit(SaveFailed)).ok();
            }
        }));
    }
}
