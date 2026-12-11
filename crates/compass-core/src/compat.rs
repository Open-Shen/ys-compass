//! Running the game on Linux: runners, prefixes, the runtime and the launch command.

mod catalogue;
mod launch;
mod runners;
mod steam;

use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

pub use catalogue::{RunnerRelease, download_runner, download_steamrt, latest_release};
pub use launch::{
    Companion, LaunchCommand, LaunchInput, LinuxOptions, PREFIX_ENV, RUNTIME_ENV, Wrappers,
    companion_command, find_on_path, first_run_command, launch_command, needs_first_run,
    stop_prefix_command,
};
pub use runners::{
    ProtonFamily, Runner, RunnerId, RunnerSource, SteamRuntime, below_floor, delete_runner,
    list_runners,
};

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
    #[error("release tag {0:?} can't be a folder name")]
    UnsafeTag(String),
    #[error("the checksum file lists no hash for {0}")]
    NoChecksum(String),
    #[error("{0:?} isn't a downloaded runner")]
    UnknownRunner(String),
    #[error("{runner} is used by {install}")]
    RunnerInUse { runner: String, install: String },
    #[error("{program} exited with {status}")]
    Failed { program: String, status: ExitStatus },
    #[error("{} has a ':', which Proton's library path list can't hold", .0.display())]
    ColonInPath(PathBuf),
}
