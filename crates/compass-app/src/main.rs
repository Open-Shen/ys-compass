#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod instance;
mod logging;
mod runtime;
mod store;
mod ui;

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result};
use compass_core::settings::{self, SETTINGS_FILE, Settings};
use tracing::{info, warn};

use crate::i18n::Locale;
use crate::runtime::Runtime;
use crate::store::SettingsStore;

fn main() -> Result<()> {
    let data_dir = settings::data_dir()?;
    fs::create_dir_all(&data_dir)
        .with_context(|| format!("create the data folder {}", data_dir.display()))?;
    logging::init(&data_dir)?;

    let Some(_lock) = instance::lock(&data_dir).context("lock the data folder")? else {
        info!(
            "Compass is already running for {}; asking it to show",
            data_dir.display()
        );
        return instance::show_first(&data_dir).context("reach the running Compass");
    };
    info!("starting with data folder {}", data_dir.display());

    let settings_path = data_dir.join(SETTINGS_FILE);
    let settings = load_settings(&settings_path)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("compass-tokio")
        .build()
        .context("start the tokio runtime")?;

    ui::run(
        SettingsStore::new(data_dir, settings_path, settings),
        Runtime(runtime.handle().clone()),
    );

    Ok(())
}

/// The saved settings; on the first start, English or the system's language if the game has it.
fn load_settings(path: &Path) -> Result<Settings> {
    match Settings::load(path) {
        Ok(Some(settings)) => Ok(settings),
        Ok(None) => {
            let mut settings = Settings::default();
            let system = sys_locale::get_locale().and_then(|tag| Locale::from_system(&tag));
            system
                .unwrap_or_default()
                .code()
                .clone_into(&mut settings.launcher.language);
            Ok(settings)
        }
        Err(error) => {
            // Kept aside, since the next save would otherwise wipe the install list.
            let kept = path.with_extension("toml.broken");
            warn!(
                "{error}; starting from defaults and keeping the old file as {}",
                kept.display()
            );
            fs::rename(path, &kept).context("keep the broken settings file")?;
            Ok(Settings::default())
        }
    }
}
