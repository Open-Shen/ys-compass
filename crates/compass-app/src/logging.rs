//! Tracing to a daily log file in the data folder, and to stderr in debug builds.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context as _, Result};
use compass_core::settings::LogLevel;
use time::Date;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;
use tracing::warn;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::filter::ParseError;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Registry, fmt, reload};

const KEPT_LOG_FILES: usize = 7;
const LOG_DIR: &str = "logs";
const LOG_PREFIX: &str = "compass";
const LOG_SUFFIX: &str = "log";
/// Keep in sync with `tracing_appender`'s daily file names.
const LOG_DATE: &[BorrowedFormatItem<'_>] = format_description!("[year]-[month]-[day]");

/// Debug and Trace turn up only these, so a new crate of ours that logs goes here.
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

#[derive(Debug, thiserror::Error)]
pub(crate) enum SaveLogError {
    #[error("no Downloads folder")]
    NoDownloads,
    #[error("no log file yet")]
    NoLog,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Starts logging, without the file log when the log folder can't be written.
pub(crate) fn init(data_dir: &Path) -> Result<()> {
    let (file, failure) = match open_log_file(data_dir) {
        Ok(file) => (Some(fmt::layer().with_ansi(false).with_writer(file)), None),
        Err(error) => (None, Some(error)),
    };
    let stderr = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr));

    let rust_log = env::var(EnvFilter::DEFAULT_ENV).ok();
    let (env_filter, invalid) = match parse_rust_log(rust_log.as_deref()) {
        Ok(env_filter) => (env_filter, None),
        Err(error) => (None, Some(error)),
    };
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

    if let Some(error) = invalid {
        warn!("ignoring RUST_LOG, the setting applies: {error}");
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

/// Parses `RUST_LOG`'s value, `None` when it's unset or blank.
fn parse_rust_log(value: Option<&str>) -> Result<Option<EnvFilter>, ParseError> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(value) => EnvFilter::builder().parse(value).map(Some),
    }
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

/// Builds the filter for `level`, with dependencies held at `info` under Debug and Trace.
fn directives(level: LogLevel) -> String {
    let ours = match level {
        LogLevel::Error => "error",
        LogLevel::Warning => "warn",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
        LogLevel::Trace => "trace",
    };
    let dependencies = match level {
        LogLevel::Debug | LogLevel::Trace => "info",
        LogLevel::Error | LogLevel::Warning | LogLevel::Info => ours,
    };
    let crates = OUR_CRATES.map(|name| format!("{name}={ours}")).join(",");

    format!("{dependencies},{crates}")
}

/// Copies the newest log to the Downloads folder, next to whatever is already there.
pub(crate) fn save_latest(data_dir: &Path) -> Result<PathBuf, SaveLogError> {
    // `dirs` reads only Linux's `user-dirs.dirs`, which a bare install may not have.
    let downloads = dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
        .filter(|dir| dir.is_dir())
        .ok_or(SaveLogError::NoDownloads)?;

    copy_newest(&data_dir.join(LOG_DIR), &downloads)
}

/// Copies the newest log in `logs`, after the day before's, to `ys-compass-<date>.log`.
///
/// Files roll over at midnight UTC, so a session that ran past it starts in the day before's.
fn copy_newest(logs: &Path, downloads: &Path) -> Result<PathBuf, SaveLogError> {
    let date = newest_log_date(logs)?.ok_or(SaveLogError::NoLog)?;
    let log = File::open(log_path(logs, date))?;
    let previous = date
        .previous_day()
        .map(|day| File::open(log_path(logs, day)));
    let previous = match previous {
        Some(Ok(previous)) => Some(previous),
        Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => None,
    };

    let mut source: Box<dyn Read> = match previous {
        Some(previous) => Box::new(previous.chain(log)),
        None => Box::new(log),
    };

    let (path, mut copy) = create_free(downloads, &format!("ys-compass-{date}"))?;
    if let Err(error) = io::copy(&mut source, &mut copy) {
        fs::remove_file(&path).ok();
        return Err(error.into());
    }

    Ok(path)
}

fn log_path(logs: &Path, date: Date) -> PathBuf {
    logs.join(format!("{LOG_PREFIX}.{date}.{LOG_SUFFIX}"))
}

/// Finds the date of the newest `compass.<date>.log` in `logs`.
fn newest_log_date(logs: &Path) -> io::Result<Option<Date>> {
    let entries = match fs::read_dir(logs) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let mut newest = None;
    for entry in entries {
        let date = entry?.file_name().to_str().and_then(log_date);
        newest = newest.max(date);
    }

    Ok(newest)
}

/// Reads the date out of a `compass.YYYY-MM-DD.log` name.
fn log_date(name: &str) -> Option<Date> {
    let date = name
        .strip_prefix(LOG_PREFIX)?
        .strip_prefix('.')?
        .strip_suffix(LOG_SUFFIX)?
        .strip_suffix('.')?;

    Date::parse(date, LOG_DATE).ok()
}

/// Creates `<stem>.log` in `dir`, or `<stem> (2).log` and up when that's taken.
fn create_free(dir: &Path, stem: &str) -> io::Result<(PathBuf, File)> {
    let mut number = 1;
    loop {
        let name = match number {
            1 => format!("{stem}.{LOG_SUFFIX}"),
            _ => format!("{stem} ({number}).{LOG_SUFFIX}"),
        };
        let path = dir.join(name);

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_trace_turn_up_only_our_crates() {
        assert_eq!(
            directives(LogLevel::Debug),
            "info,ys_compass=debug,compass_core=debug,open_shen_install=debug"
        );
        assert_eq!(
            directives(LogLevel::Trace),
            "info,ys_compass=trace,compass_core=trace,open_shen_install=trace"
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

    #[test]
    fn a_blank_rust_log_counts_as_unset_and_a_bad_one_as_an_error() {
        assert!(matches!(parse_rust_log(None), Ok(None)), "unset");
        assert!(matches!(parse_rust_log(Some("")), Ok(None)), "empty");
        assert!(matches!(parse_rust_log(Some("  ")), Ok(None)), "blank");
        assert!(
            matches!(parse_rust_log(Some("debug")), Ok(Some(_))),
            "valid"
        );
        assert!(parse_rust_log(Some("debug,wgpu=loud")).is_err(), "invalid");
    }

    #[test]
    fn saved_logs_take_the_next_free_name_and_overwrite_nothing() {
        let (logs, downloads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(logs.path().join("compass.2026-12-09.log"), "old").unwrap();
        fs::write(logs.path().join("compass.2026-12-11.log"), "new").unwrap();
        fs::write(logs.path().join("notes.txt"), "not a log").unwrap();

        let first = copy_newest(logs.path(), downloads.path()).unwrap();
        fs::write(&first, "edited by the user").unwrap();
        let second = copy_newest(logs.path(), downloads.path()).unwrap();
        let third = copy_newest(logs.path(), downloads.path()).unwrap();

        assert_eq!(first, downloads.path().join("ys-compass-2026-12-11.log"));
        assert_eq!(
            second,
            downloads.path().join("ys-compass-2026-12-11 (2).log")
        );
        assert_eq!(
            third,
            downloads.path().join("ys-compass-2026-12-11 (3).log")
        );
        assert_eq!(fs::read_to_string(&first).unwrap(), "edited by the user");
        assert_eq!(fs::read_to_string(&third).unwrap(), "new");
    }

    #[test]
    fn a_save_after_midnight_utc_starts_with_the_day_before() {
        let (logs, downloads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(logs.path().join("compass.2026-11-29.log"), "too old\n").unwrap();
        fs::write(logs.path().join("compass.2026-11-30.log"), "started\n").unwrap();
        fs::write(logs.path().join("compass.2026-12-01.log"), "failed\n").unwrap();

        let copy = copy_newest(logs.path(), downloads.path()).unwrap();

        assert_eq!(copy, downloads.path().join("ys-compass-2026-12-01.log"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "started\nfailed\n");
    }

    #[test]
    fn only_logs_named_for_a_real_date_count() {
        let (logs, downloads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(logs.path().join("compass.2026-12-10.log"), "today").unwrap();
        for stray in [
            "compass.backup.log",
            "compass.old.log",
            "compass.2026-12-1.log",
            "compass.2026-13-01.log",
            "compass.20261-2-10.log",
            "compass.2026-12-10.log.bak",
        ] {
            fs::write(logs.path().join(stray), "stray").unwrap();
        }

        let copy = copy_newest(logs.path(), downloads.path()).unwrap();

        assert_eq!(copy, downloads.path().join("ys-compass-2026-12-10.log"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "today");
    }

    #[test]
    fn saving_with_no_log_yet_says_so() {
        let (logs, downloads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let missing = logs.path().join("never-made");

        assert!(matches!(
            copy_newest(&missing, downloads.path()),
            Err(SaveLogError::NoLog)
        ));
        assert!(matches!(
            copy_newest(logs.path(), downloads.path()),
            Err(SaveLogError::NoLog)
        ));
    }
}
