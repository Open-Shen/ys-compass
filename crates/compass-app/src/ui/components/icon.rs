//! The Fluent UI System and Font Awesome glyphs the shell draws, and the asset source serving them.

use std::borrow::Cow;

use anyhow::Result;
use gpui_kit::assets::{Assets, IconNamed};
use gpui_kit::{AssetSource, SharedString};

/// The asset path of an icon under `assets/icons/`, and its bytes.
macro_rules! icon {
    ($file:literal) => {
        (
            concat!("icons/", $file),
            include_bytes!(concat!("../../../../../assets/icons/", $file)),
        )
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    Back,
    Menu,
    Home,
    Repair,
    Mods,
    Server,
    Network,
    GameSettings,
    AppSettings,
    Minimize,
    CaptionClose,
    Close,
    ChevronDown,
    Info,
    Calendar,
    Megaphone,
    Bell,
    /// Font Awesome's solid bell, while the notifications drawer is open.
    BellOpen,
    ChevronLeft,
    ChevronRight,
    ChevronDoubleRight,
    Download,
    Sync,
    Clock,
    Folder,
    /// Font Awesome's solid folder-open, on Change Game Location.
    FolderOpen,
    Image,
    /// Font Awesome's regular image, on App Settings' Select.
    Picture,
    Delete,
    Code,
    Pause,
    Play,
    /// Font Awesome's solid expand and compress, on the Window Size radios.
    Expand,
    Compress,
    /// The badge on a failure's info bar.
    ErrorCircle,
    /// The Error dialog's title glyph, Font Awesome's solid circle-xmark as in Collapse.
    DialogError,
    Copy,
    /// A Copy button's glyph for a moment after it copied.
    Copied,
    OpenExternal,
    Reveal,
    Conceal,
    /// Font Awesome's brand glyphs and solid house, on a server's social rail.
    YouTube,
    Twitter,
    Discord,
    Reddit,
    Messenger,
    WhatsApp,
    Homepage,
}

impl Glyph {
    const ALL: [Self; 48] = [
        Self::Back,
        Self::Menu,
        Self::Home,
        Self::Repair,
        Self::Mods,
        Self::Server,
        Self::Network,
        Self::GameSettings,
        Self::AppSettings,
        Self::Minimize,
        Self::CaptionClose,
        Self::Close,
        Self::ChevronDown,
        Self::Info,
        Self::Calendar,
        Self::Megaphone,
        Self::Bell,
        Self::BellOpen,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronDoubleRight,
        Self::Download,
        Self::Sync,
        Self::Clock,
        Self::Folder,
        Self::FolderOpen,
        Self::Image,
        Self::Picture,
        Self::Delete,
        Self::Code,
        Self::Pause,
        Self::Play,
        Self::Expand,
        Self::Compress,
        Self::ErrorCircle,
        Self::DialogError,
        Self::Copy,
        Self::Copied,
        Self::OpenExternal,
        Self::Reveal,
        Self::Conceal,
        Self::YouTube,
        Self::Twitter,
        Self::Discord,
        Self::Reddit,
        Self::Messenger,
        Self::WhatsApp,
        Self::Homepage,
    ];

    const fn file(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Back => icon!("fluent/arrow_left.svg"),
            Self::Menu => icon!("fluent/navigation.svg"),
            Self::Home => icon!("fluent/home.svg"),
            Self::Repair => icon!("fluent/wrench.svg"),
            Self::Mods => icon!("fluent/puzzle_piece.svg"),
            Self::Server => icon!("fluent/server.svg"),
            Self::Network => icon!("fluent/globe.svg"),
            Self::GameSettings => icon!("fluent/options.svg"),
            Self::AppSettings => icon!("fluent/settings.svg"),
            Self::Minimize => icon!("caption/minimize.svg"),
            Self::CaptionClose => icon!("caption/close.svg"),
            Self::Close => icon!("fluent/dismiss.svg"),
            Self::ChevronDown => icon!("fluent/chevron_down.svg"),
            Self::Info => icon!("fluent/info.svg"),
            Self::Calendar => icon!("fluent/calendar_ltr.svg"),
            Self::Megaphone => icon!("fluent/megaphone.svg"),
            Self::Bell => icon!("fontawesome/bell.svg"),
            Self::BellOpen => icon!("fontawesome/bell-solid.svg"),
            Self::ChevronLeft => icon!("fluent/chevron_left.svg"),
            Self::ChevronRight => icon!("fluent/chevron_right.svg"),
            Self::ChevronDoubleRight => icon!("fluent/chevron_double_right.svg"),
            Self::Download => icon!("fluent/arrow_download.svg"),
            Self::Sync => icon!("fluent/arrow_sync.svg"),
            Self::Clock => icon!("fluent/clock.svg"),
            Self::Folder => icon!("fluent/folder_open.svg"),
            Self::FolderOpen => icon!("fontawesome/folder-open.svg"),
            Self::Image => icon!("fluent/image.svg"),
            Self::Picture => icon!("fontawesome/image.svg"),
            Self::Delete => icon!("fluent/delete.svg"),
            Self::Code => icon!("fluent/code.svg"),
            Self::Pause => icon!("fontawesome/pause.svg"),
            Self::Play => icon!("fontawesome/play.svg"),
            Self::Expand => icon!("fontawesome/expand.svg"),
            Self::Compress => icon!("fontawesome/compress.svg"),
            Self::ErrorCircle => icon!("fluent/error_circle.svg"),
            Self::DialogError => icon!("fontawesome/circle-xmark.svg"),
            Self::Copy => icon!("fluent/copy.svg"),
            Self::Copied => icon!("fluent/checkmark.svg"),
            Self::OpenExternal => icon!("fluent/open.svg"),
            Self::Reveal => icon!("fluent/eye.svg"),
            Self::Conceal => icon!("fluent/eye_off.svg"),
            Self::YouTube => icon!("fontawesome/youtube.svg"),
            Self::Twitter => icon!("fontawesome/x-twitter.svg"),
            Self::Discord => icon!("fontawesome/discord.svg"),
            Self::Reddit => icon!("fontawesome/reddit-alien.svg"),
            Self::Messenger => icon!("fontawesome/facebook-messenger.svg"),
            Self::WhatsApp => icon!("fontawesome/whatsapp.svg"),
            Self::Homepage => icon!("fontawesome/house.svg"),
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
