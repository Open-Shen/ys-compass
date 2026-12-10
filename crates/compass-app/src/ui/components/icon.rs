//! The Fluent UI System and Font Awesome glyphs the shell draws, and the asset source serving them.

use std::borrow::Cow;

use anyhow::Result;
use gpui_kit::assets::{Assets, IconNamed};
use gpui_kit::{AssetSource, SharedString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    Back,
    Menu,
    Home,
    Repair,
    GameSettings,
    AppSettings,
    Minimize,
    Close,
    ChevronDown,
    Info,
    Bell,
    ChevronLeft,
    ChevronRight,
    ChevronDoubleRight,
    Download,
    Sync,
    Clock,
    Folder,
    Image,
    Delete,
    Code,
    Pause,
    Play,
}

impl Glyph {
    const ALL: [Self; 23] = [
        Self::Back,
        Self::Menu,
        Self::Home,
        Self::Repair,
        Self::GameSettings,
        Self::AppSettings,
        Self::Minimize,
        Self::Close,
        Self::ChevronDown,
        Self::Info,
        Self::Bell,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronDoubleRight,
        Self::Download,
        Self::Sync,
        Self::Clock,
        Self::Folder,
        Self::Image,
        Self::Delete,
        Self::Code,
        Self::Pause,
        Self::Play,
    ];

    const fn file(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Back => (
                "icons/fluent/arrow_left.svg",
                include_bytes!("../../../../../assets/icons/fluent/arrow_left.svg"),
            ),
            Self::Menu => (
                "icons/fluent/navigation.svg",
                include_bytes!("../../../../../assets/icons/fluent/navigation.svg"),
            ),
            Self::Home => (
                "icons/fluent/home.svg",
                include_bytes!("../../../../../assets/icons/fluent/home.svg"),
            ),
            Self::Repair => (
                "icons/fluent/wrench.svg",
                include_bytes!("../../../../../assets/icons/fluent/wrench.svg"),
            ),
            Self::GameSettings => (
                "icons/fluent/options.svg",
                include_bytes!("../../../../../assets/icons/fluent/options.svg"),
            ),
            Self::AppSettings => (
                "icons/fluent/settings.svg",
                include_bytes!("../../../../../assets/icons/fluent/settings.svg"),
            ),
            Self::Minimize => (
                "icons/fluent/subtract.svg",
                include_bytes!("../../../../../assets/icons/fluent/subtract.svg"),
            ),
            Self::Close => (
                "icons/fluent/dismiss.svg",
                include_bytes!("../../../../../assets/icons/fluent/dismiss.svg"),
            ),
            Self::ChevronDown => (
                "icons/fluent/chevron_down.svg",
                include_bytes!("../../../../../assets/icons/fluent/chevron_down.svg"),
            ),
            Self::Info => (
                "icons/fluent/info.svg",
                include_bytes!("../../../../../assets/icons/fluent/info.svg"),
            ),
            Self::Bell => (
                "icons/fontawesome/bell.svg",
                include_bytes!("../../../../../assets/icons/fontawesome/bell.svg"),
            ),
            Self::ChevronLeft => (
                "icons/fluent/chevron_left.svg",
                include_bytes!("../../../../../assets/icons/fluent/chevron_left.svg"),
            ),
            Self::ChevronRight => (
                "icons/fluent/chevron_right.svg",
                include_bytes!("../../../../../assets/icons/fluent/chevron_right.svg"),
            ),
            Self::ChevronDoubleRight => (
                "icons/fluent/chevron_double_right.svg",
                include_bytes!("../../../../../assets/icons/fluent/chevron_double_right.svg"),
            ),
            Self::Download => (
                "icons/fluent/arrow_download.svg",
                include_bytes!("../../../../../assets/icons/fluent/arrow_download.svg"),
            ),
            Self::Sync => (
                "icons/fluent/arrow_sync.svg",
                include_bytes!("../../../../../assets/icons/fluent/arrow_sync.svg"),
            ),
            Self::Clock => (
                "icons/fluent/clock.svg",
                include_bytes!("../../../../../assets/icons/fluent/clock.svg"),
            ),
            Self::Folder => (
                "icons/fluent/folder_open.svg",
                include_bytes!("../../../../../assets/icons/fluent/folder_open.svg"),
            ),
            Self::Image => (
                "icons/fluent/image.svg",
                include_bytes!("../../../../../assets/icons/fluent/image.svg"),
            ),
            Self::Delete => (
                "icons/fluent/delete.svg",
                include_bytes!("../../../../../assets/icons/fluent/delete.svg"),
            ),
            Self::Code => (
                "icons/fluent/code.svg",
                include_bytes!("../../../../../assets/icons/fluent/code.svg"),
            ),
            Self::Pause => (
                "icons/fontawesome/pause.svg",
                include_bytes!("../../../../../assets/icons/fontawesome/pause.svg"),
            ),
            Self::Play => (
                "icons/fontawesome/play.svg",
                include_bytes!("../../../../../assets/icons/fontawesome/play.svg"),
            ),
        }
    }
}

impl IconNamed for Glyph {
    fn path(self) -> SharedString {
        SharedString::new_static(self.file().0)
    }
}

/// Our glyphs first, then Kit's Lucide set for its own components.
#[derive(Debug)]
pub(crate) struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let ours = Glyph::ALL
            .into_iter()
            .map(Glyph::file)
            .find(|(at, _)| *at == path);
        match ours {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut found = Assets.list(path)?;
        found.extend(
            Glyph::ALL
                .into_iter()
                .map(|glyph| glyph.file().0)
                .filter(|at| at.starts_with(path))
                .map(SharedString::new_static),
        );

        Ok(found)
    }
}
