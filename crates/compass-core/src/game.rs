//! One game folder: what's installed, what an update needs, and launching it.

mod config_ini;
mod install;
mod launch;
mod launch_plan;
mod plan;
pub(crate) mod process;
mod settings;
mod version;
mod voice;

use std::io;
use std::path::PathBuf;

pub(crate) use install::{DriveShare, remove_entry};
pub use install::{
    Entries, FollowedLink, Install, LinkedFiles, OtherInstalls, PatchRecord, Shown, is_linked,
    refuse_linked_folder, refuse_listed, split_entries,
};
#[cfg(windows)]
pub use launch::launch_elevated;
pub(crate) use launch::starts_with_plain;
#[cfg(any(windows, test))]
pub use launch::without_verbatim_prefix;
pub use launch::{GameState, LaunchSpec, watch_game};
pub(crate) use launch_plan::astrolabe_relative;
pub use launch_plan::{
    Astrolabe, LaunchFiles, LaunchFilesError, LaunchPlan, LaunchRefusal, copy_foreign_aside,
    discard_stale_backup, launch_plan, needs_ban_risk_notice, put_back_official,
    restore_leftover_patch, settle, stage,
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
    #[error("{0} is a link where a job writes a whole file or folder")]
    Link(PathBuf),
    #[error("{0} is a link whose target is missing or loops")]
    LinkUnreachable(PathBuf),
    #[error("{0} is a link into the game folder or another link's target")]
    LinkOverlaps(PathBuf),
    #[error("{0} is a link into another game folder")]
    LinkIntoGame(PathBuf),
    #[error("{0} is shared with another listed install")]
    Shared(PathBuf),
    #[error("{0} is a hard link, which a job writing in place would change under every name")]
    HardLinked(PathBuf),
    #[error("the links changed since they were listed")]
    LinksChanged,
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
}
