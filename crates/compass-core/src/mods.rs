//! Mods: the library in the data folder and placing them in the game folder for a launch.

mod library;
mod placement;

use std::io;
use std::path::PathBuf;

pub use library::{
    ChainloadDll, CompanionProgram, CompanionStart, Mod, ModId, ModLibrary, ModManifest, Preset,
    ProxyDll,
};
pub use placement::{
    CompanionStep, FileCopy, InstallMods, PlacedFile, Placement, Plan, Start, Target, plan,
    start_order,
};

#[derive(Debug, thiserror::Error)]
pub enum ModsError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("mod.toml: {0}")]
    Decode(#[from] toml::de::Error),
    #[error("mod.toml: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error("{0:?} isn't a mod folder name")]
    BadId(String),
    #[error("{0} names a path outside its mod folder")]
    BadPath(String),
    #[error("{0} is a name Compass manages")]
    ReservedName(String),
    #[error("{} is a symlink, which a mod can't hold", .0.display())]
    Symlink(PathBuf),
    #[error("{} holds the mod library", .0.display())]
    SourceHoldsLibrary(PathBuf),
    #[error("{} is, holds or sits inside a game folder", .0.display())]
    SourceOverlapsGame(PathBuf),
    #[error("the mod has no file {0}")]
    MissingFile(String),
    #[error("{holder} already loads as {name}, so {other} can't")]
    ProxyConflict {
        name: String,
        holder: String,
        other: String,
    },
    #[error("{holder} already starts the game, so {other} can't")]
    WrappingConflict { holder: String, other: String },
    #[error("{} already exists in the game folder", .0.display())]
    Occupied(PathBuf),
    #[error("the last launch's mod files aren't all removed yet")]
    Uncleaned,
}
