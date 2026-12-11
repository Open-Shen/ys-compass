//! Tracing to a daily log file in the data folder, and to stderr in debug builds.

use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context as _, Result};
use compass_core::settings::LogLevel;
use tracing::warn;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Registry, fmt, reload};

const KEPT_LOG_FILES: usize = 7;
const LOG_DIR: &str = "logs";
const LOG_PREFIX: &str = "compass";
const LOG_SUFFIX: &str = "log";

/// The crates Debug and Trace turn up, `ys_compass` being this binary.
const OUR_CRATES: [&str; 3] = [
    env!("CARGO_CRATE_NAME"),
    "compass_core",
    "open_shen_install",
];

static FILTER: OnceLock<Filter> = OnceLock::new();

struct Filter {
    handle: reload::Handle<EnvFilter, Registry>,
    /// Did `RUST_LOG` set the filter?
    from_env: bool,
}

/// Starts logging, without the file log when the log folder can't be written.
pub(crate) fn init(data_dir: &Path) -> Result<()> {
    let (file, failure) = match open_log_file(data_dir) {
        Ok(file) => (Some(fmt::layer().with_ansi(false).with_writer(file)), None),
        Err(error) => (None, Some(error)),
    };
    let stderr = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr));

    let env_filter = EnvFilter::try_from_default_env().ok();
    let from_env = env_filter.is_some();
    let (filter, handle) = reload::Layer::new(
        env_filter.unwrap_or_else(|| EnvFilter::new(directives(LogLevel::default()))),
    );

    tracing_subscriber::registry()
        .with(filter)
        .with(file)
        .with(stderr)
        .try_init()
        .context("install the log subscriber")?;
    FILTER.set(Filter { handle, from_env }).ok();

    if let Some(error) = failure {
        warn!("logging without a file: {error:#}");
    }

    Ok(())
}

fn open_log_file(data_dir: &Path) -> Result<RollingFileAppender> {
    let logs = data_dir.join(LOG_DIR);
    fs::create_dir_all(&logs).context("create the log folder")?;

    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_PREFIX)
        .filename_suffix(LOG_SUFFIX)
        .max_log_files(KEPT_LOG_FILES)
        .build(logs)
        .context("open the log folder")
}

/// Logs at `level` from now on, unless `RUST_LOG` set the filter.
pub(crate) fn set_level(level: LogLevel) {
    let Some(filter) = FILTER.get() else {
        return;
    };
    if filter.from_env {
        return;
    }

    if let Err(error) = filter.handle.reload(EnvFilter::new(directives(level))) {
        warn!("couldn't change the log level: {error}");
    }
}

/// Is `RUST_LOG` deciding the log level instead of the setting?
pub(crate) fn level_from_env() -> bool {
    FILTER.get().is_some_and(|filter| filter.from_env)
}

/// The filter for `level`, with dependencies held at `warn` under Debug and Trace.
fn directives(level: LogLevel) -> String {
    let ours = match level {
        LogLevel::Error => "error",
        LogLevel::Warning => "warn",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
        LogLevel::Trace => "trace",
    };
    let dependencies = match level {
        LogLevel::Debug | LogLevel::Trace => "warn",
        LogLevel::Error | LogLevel::Warning | LogLevel::Info => ours,
    };
    let crates = OUR_CRATES.map(|name| format!("{name}={ours}")).join(",");

    format!("{dependencies},{crates}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_trace_turn_up_only_our_crates() {
        assert_eq!(
            directives(LogLevel::Debug),
            "warn,ys_compass=debug,compass_core=debug,open_shen_install=debug"
        );
        assert_eq!(
            directives(LogLevel::Trace),
            "warn,ys_compass=trace,compass_core=trace,open_shen_install=trace"
        );
        assert_eq!(
            directives(LogLevel::Info),
            "info,ys_compass=info,compass_core=info,open_shen_install=info"
        );
        assert_eq!(
            directives(LogLevel::Warning),
            "warn,ys_compass=warn,compass_core=warn,open_shen_install=warn"
        );
        assert_eq!(
            directives(LogLevel::Error),
            "error,ys_compass=error,compass_core=error,open_shen_install=error"
        );

        for level in [LogLevel::Error, LogLevel::Info, LogLevel::Trace] {
            assert!(
                EnvFilter::try_new(directives(level)).is_ok(),
                "{level:?} parses"
            );
        }
    }
}
