//! Running the game on Linux: runners, prefixes, the Steam Linux Runtime and the launch command.

mod catalogue;
mod launch;
mod runners;
mod steam;

use std::io;
use std::process::ExitStatus;

pub use catalogue::{
    RunnerRelease, STEAMRT_VERSION, download_runner, download_steamrt, latest_release,
};
pub use launch::{
    Companion, LaunchCommand, LaunchInput, LinuxOptions, Wrappers, companion_command, find_on_path,
    first_run_command, launch_command, needs_first_run,
};
pub use runners::{
    ProtonFamily, Runner, RunnerId, RunnerSource, below_floor, delete_runner, list_runners,
};
pub use steam::{library_folders, steam_runners};

#[derive(Debug, thiserror::Error)]
pub enum CompatError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Fischl(#[from] fischl::FischlError),
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("release {0} has no x86_64 archive with a checksum file")]
    NoArchive(String),
    #[error("the checksum file lists no hash for {0}")]
    NoChecksum(String),
    #[error("{runner} is used by {install}")]
    RunnerInUse { runner: String, install: String },
    #[error("{program} exited with {status}")]
    Failed { program: String, status: ExitStatus },
}
