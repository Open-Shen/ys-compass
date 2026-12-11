//! One game folder: what's installed, what an update needs, and launching it.

mod config_ini;
mod install;
mod launch;
mod launch_plan;
mod plan;
pub(crate) mod process;
mod settings;
pub(crate) mod user_reg;
mod version;
mod voice;

use std::io;
use std::path::PathBuf;

pub use install::{Entries, Install, PatchRecord, refuse_linked_folder, split_entries};
pub use launch::{GameState, LaunchSpec, launch_elevated, watch_game};
pub use launch_plan::{
    LaunchFiles, LaunchFilesError, LaunchPlan, LaunchRefusal, discard_stale_backup, launch_plan,
    needs_ban_risk_notice, restore_leftover_patch, settle, stage,
};
pub use plan::{Categorized, Hold, UpdatePlan, check_space, select_manifests, update_plan};
pub use settings::{GameSettings, Resolution, WindowMode};
pub use version::{BadVersion, Version};
pub use voice::VoicePack;

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("file access: {0}")]
    Io(#[from] io::Error),
    #[error("{0} doesn't hold the game executable and its data folder")]
    NotAGameFolder(PathBuf),
    #[error(
        "refusing {0}: a drive root, the home folder or a folder above it can't be a game folder"
    )]
    RefusedFolder(PathBuf),
    #[error("{0} is a link, and jobs don't run on a game folder holding one")]
    Link(PathBuf),
    #[error("{0} is reached through a link, so Compass won't delete it")]
    LinkedFolder(PathBuf),
    #[error("{0} holds files that aren't the game's")]
    NotEmpty(PathBuf),
    #[error("can't write to {0}")]
    NotWritable(PathBuf),
    #[error("the build has no {0:?} manifest")]
    ManifestMissing(String),
    #[error("needs {needed} bytes free, the volume has {available}")]
    NoSpace { needed: u64, available: u64 },
    #[error("the game is running")]
    GameRunning,
    #[error("the game hasn't saved its settings yet")]
    NoSettings,
    #[error("the game's {0} value can't be read, so Compass won't rewrite it")]
    SettingsUnreadable(&'static str),
    #[cfg(not(windows))]
    #[error("a wineserver is still running in the prefix")]
    WineserverRunning,
    #[cfg(not(windows))]
    #[error("launching on official servers isn't built for this platform here")]
    LaunchNotBuiltHere,
    #[cfg(windows)]
    #[error("an elevated launch can't carry environment variables")]
    LaunchEnvUnsupported,
    #[cfg(windows)]
    #[error("ShellExecuteW failed with code {0}")]
    LaunchFailed(isize),
}
