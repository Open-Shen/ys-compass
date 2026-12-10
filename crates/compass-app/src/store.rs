//! The loaded `compass.toml`, shared by the views that read or change it.

use std::path::{Path, PathBuf};

use compass_core::settings::{Launcher, Settings, SettingsError};
use gpui_kit::Context;

pub(crate) struct SettingsStore {
    data_dir: PathBuf,
    path: PathBuf,
    settings: Settings,
}

impl SettingsStore {
    pub(crate) fn new(data_dir: PathBuf, path: PathBuf, settings: Settings) -> Self {
        Self { data_dir, path, settings }
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Applies `change`, writes the file and tells the observers.
    pub(crate) fn update_launcher(
        &mut self,
        change: impl FnOnce(&mut Launcher),
        cx: &mut Context<'_, Self>,
    ) -> Result<(), SettingsError> {
        change(&mut self.settings.launcher);
        cx.notify();

        self.settings.save(&self.path)
    }
}
