//! Tracing to a daily log file in the data folder, and to stderr in debug builds.

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result};
use tracing::warn;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, fmt};

const KEPT_LOG_FILES: usize = 7;

/// Starts logging, without the file log when the log folder can't be written.
pub(crate) fn init(data_dir: &Path) -> Result<()> {
    let (file, failure) = match open_log_file(data_dir) {
        Ok(file) => (Some(fmt::layer().with_ansi(false).with_writer(file)), None),
        Err(error) => (None, Some(error)),
    };
    let stderr = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr));

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(file)
        .with(stderr)
        .try_init()
        .context("install the log subscriber")?;

    if let Some(error) = failure {
        warn!("logging without a file: {error:#}");
    }

    Ok(())
}

fn open_log_file(data_dir: &Path) -> Result<RollingFileAppender> {
    let logs = data_dir.join("logs");
    fs::create_dir_all(&logs).context("create the log folder")?;

    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("compass")
        .filename_suffix("log")
        .max_log_files(KEPT_LOG_FILES)
        .build(logs)
        .context("open the log folder")
}
