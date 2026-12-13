#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod art;
#[cfg(any(windows, test))]
mod broker;
mod games;
mod i18n;
mod instance;
mod logging;
mod news;
mod restart;
mod runtime;
mod server_use;
mod store;
mod terminal;
mod ui;
mod video;

use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, panic};

use anyhow::{Context as _, Result};
use compass_core::settings::{self, Launcher, SETTINGS_FILE, Settings};
use tracing::{error, info, warn};

use crate::i18n::Locale;
use crate::runtime::Runtime;
use crate::store::SettingsStore;

fn main() -> ExitCode {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == broker::SUBCOMMAND)
    {
        return broker::serve(std::env::args_os().skip(2));
    }

    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!("{error:#}");
            show_fatal(&format!("YS Compass couldn't start: {error:#}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let data_dir = settings::data_dir()?;
    fs::create_dir_all(&data_dir)
        .with_context(|| format!("create the data folder {}", data_dir.display()))?;
    logging::init(&data_dir)?;
    log_panics();

    let Some(lock) = instance::lock(&data_dir).context("lock the data folder")? else {
        info!(
            "Compass is already running for {}; asking it to show",
            data_dir.display()
        );
        return instance::show_first(&data_dir).context("reach the running Compass");
    };

    info!("starting with data folder {}", data_dir.display());

    let settings_path = data_dir.join(SETTINGS_FILE);
    let settings = load_settings(&settings_path)?;
    logging::set_level(settings.launcher.log_level);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("compass-tokio")
        .build()
        .context("start the tokio runtime")?;

    #[cfg(windows)]
    runtime.spawn(broker::start_for_session(
        settings
            .installs
            .iter()
            .map(|install| install.folder.clone())
            .collect(),
    ));

    ui::run(
        SettingsStore::new(data_dir.clone(), settings_path, settings),
        Runtime(runtime.handle().clone()),
    );

    // Let go first: dropping the runtime waits on a startup UAC prompt still open.
    drop(lock);
    restart::run_requested(&data_dir);

    Ok(())
}

/// Sends panics to the log too, since a Windows release build has no stderr to print them on.
fn log_panics() {
    let print = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        error!("{info}");
        print(info);
    }));
}

#[cfg(windows)]
fn show_fatal(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, caption) = (wide(message), wide("YS Compass"));

    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_fatal(message: &str) {
    eprintln!("{message}");
}

/// Falls back to English when the saved language isn't one of the 15.
fn check_language(launcher: &mut Launcher) {
    if Locale::from_code(&launcher.language).is_none() {
        warn!("unknown language {:?}, using English", launcher.language);
        Locale::default().code().clone_into(&mut launcher.language);
    }
}

/// Loads the saved settings, or picks the system's language on the first start.
///
/// A file that won't parse is moved aside and the defaults are used.
fn load_settings(path: &Path) -> Result<Settings> {
    let error = match Settings::load(path) {
        Ok(Some(mut settings)) => {
            check_language(&mut settings.launcher);
            games::settle_region(&mut settings);
            games::settle_install(&mut settings);
            return Ok(settings);
        }
        Ok(None) => return Ok(saved(first_start_settings(), path)),
        Err(error) => error,
    };

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let Some(kept) = settings::broken_file_backup(&error, now.as_secs()) else {
        return Err(error).context("read the settings file");
    };

    // Kept aside, since the next save would otherwise wipe the install list.
    warn!(
        "{error}; starting from defaults and keeping the old file as {}",
        kept.display()
    );
    fs::rename(path, &kept).context("keep the broken settings file")?;

    Ok(saved(Settings::default(), path))
}

/// Writes fresh defaults at once, or the `[server]` admin token changes every start until a save.
fn saved(settings: Settings, path: &Path) -> Settings {
    if let Err(error) = settings.save(path) {
        warn!("couldn't save the first settings: {error}");
    }

    settings
}

fn first_start_settings() -> Settings {
    let mut settings = Settings::default();
    let system = sys_locale::get_locale().and_then(|tag| Locale::from_system(&tag));
    system
        .unwrap_or_default()
        .code()
        .clone_into(&mut settings.launcher.language);

    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_language_falls_back_to_english() {
        let mut unknown = Launcher {
            language: "xx-yy".to_owned(),
            ..Launcher::default()
        };
        let mut known = Launcher {
            language: "ja-jp".to_owned(),
            ..Launcher::default()
        };

        check_language(&mut unknown);
        check_language(&mut known);

        assert_eq!(unknown.language, "en-us", "unknown code");
        assert_eq!(known.language, "ja-jp", "one of the 15 stays");
    }
}
