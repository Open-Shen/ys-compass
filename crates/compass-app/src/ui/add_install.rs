//! The Add an install dialog: download a new install, use a folder that holds one, or detect them.

use std::path::{Path, PathBuf};

use anyhow::Result;
use compass_core::game::{self, GameError, VoicePack};
use compass_core::hyp::Region;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, PathPromptOptions, Role, SharedString, Window, div, text};

use super::errors::game_error_text;
use super::field;
use crate::games::{
    Games, JobKind, add_install, is_listed, region_install, region_name, selected_region,
};
use crate::i18n::t;
use crate::store::SettingsStore;

const DIALOG_REM: f32 = 32.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Download,
    Existing,
    Detect,
}

impl Mode {
    const ALL: [Self; 3] = [Self::Download, Self::Existing, Self::Detect];
}

pub(crate) struct AddInstall {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    mode: Mode,
    region: Region,
    voice_packs: Vec<VoicePack>,
    folder: Entity<InputState>,
    error: Option<String>,
    /// The folder holds an install: offer to use it instead of downloading.
    offer_existing: bool,
    checking: bool,
}

impl AddInstall {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let region = selected_region(&store.read(cx).settings().launcher);

        Self {
            store,
            games,
            mode: Mode::Download,
            region,
            voice_packs: vec![VoicePack::EnglishUs],
            folder: cx
                .new(|cx| InputState::new(window, cx).placeholder(t("add.folder_placeholder"))),
            error: None,
            offer_existing: false,
            checking: false,
        }
    }

    fn browse(window: &mut Window, cx: &mut Context<'_, Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });

        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            this.update_in(cx, |this, window, cx| {
                let shown = path.display().to_string();
                this.folder
                    .update(cx, |input, cx| input.set_value(shown, window, cx));
                this.error = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Checks the folder off the UI thread, then adds the install and closes the dialog.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.mode == Mode::Detect {
            self.games.update(cx, Games::detect);
            window.close_dialog(cx);
            return;
        }

        let typed = self.folder.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            self.error = Some(t("add.folder_missing"));
            cx.notify();
            return;
        }

        let installs = &self.store.read(cx).settings().installs;
        if self.mode == Mode::Download && region_install(installs, self.region).is_some() {
            self.error = Some(refusal_text(&Refusal::RegionTaken));
            cx.notify();
            return;
        }

        let folder = PathBuf::from(typed);
        let listed: Vec<_> = installs
            .iter()
            .map(|install| install.folder.clone())
            .collect();
        let (mode, region) = (self.mode, self.region);
        let checked =
            cx.background_spawn(async move { check_folder(mode, &folder, region, &listed) });
        self.checking = true;
        self.error = None;
        self.offer_existing = false;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let checked = checked.await;
            this.update_in(cx, |this, window, cx| {
                this.checking = false;
                match checked {
                    Ok((folder, region)) => {
                        if this.add(folder, region, cx) {
                            window.close_dialog(cx);
                        } else {
                            this.error = Some(refusal_text(&Refusal::RegionTaken));
                            cx.notify();
                        }
                    }
                    Err(refusal) => {
                        tracing::debug!("refused the folder: {refusal:?}");
                        this.offer_existing = matches!(refusal, Refusal::HoldsInstall);
                        this.error = Some(refusal_text(&refusal));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Lists the install and starts its download, or returns false when its region has one.
    fn add(&mut self, folder: PathBuf, region: Region, cx: &mut Context<'_, Self>) -> bool {
        let voice_packs = match self.mode {
            Mode::Download => self.voice_packs.clone(),
            Mode::Existing | Mode::Detect => Vec::new(),
        };

        let added = self.store.update(cx, |store, cx| {
            let mut added = None;
            store.update_settings(
                |settings| added = add_install(settings, folder, region, voice_packs),
                cx,
            );

            added
        });
        let Some(install) = added else {
            return false;
        };

        if self.mode == Mode::Download {
            self.games.update(cx, |games, cx| {
                games.start_job(&install, JobKind::Install, cx);
            });
        }

        true
    }
}

/// Why the folder can't be added.
#[derive(Debug)]
enum Refusal {
    Listed,
    /// The region already has its one install.
    RegionTaken,
    /// A download into a folder that already holds an install, which can be used as it is.
    HoldsInstall,
    Game(GameError),
}

fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Listed => t("add.already_listed"),
        Refusal::RegionTaken => t("add.region_taken"),
        Refusal::HoldsInstall => t("add.holds_install"),
        Refusal::Game(error) => game_error_text(error),
    }
}

/// Runs the folder guard off the UI thread and returns the canonical folder to save.
///
/// A download needs an empty or half-downloaded folder, an existing one a game folder.
fn check_folder(
    mode: Mode,
    folder: &Path,
    region: Region,
    listed: &[PathBuf],
) -> Result<(PathBuf, Region), Refusal> {
    let install = match mode {
        Mode::Download => {
            if game::Install::open(folder).is_ok() {
                return Err(Refusal::HoldsInstall);
            }

            let install = game::Install::prepare(folder, region).map_err(Refusal::Game)?;
            install.check_fresh().map_err(Refusal::Game)?;
            install
        }
        Mode::Existing | Mode::Detect => game::Install::open(folder).map_err(Refusal::Game)?,
    };

    if is_listed(listed, install.folder()) {
        return Err(Refusal::Listed);
    }

    Ok((install.folder().to_owned(), install.region()))
}

impl Render for AddInstall {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let mode_index = Mode::ALL
            .iter()
            .position(|mode| *mode == self.mode)
            .unwrap_or(0);
        let confirm_label = match self.mode {
            Mode::Download => t("add.confirm_download"),
            Mode::Existing => t("add.confirm_existing"),
            Mode::Detect => t("installs.detect"),
        };

        v_flex()
            .gap_4()
            .child(
                TabBar::new("add-mode")
                    .segmented()
                    .selected_index(mode_index)
                    .children([
                        Tab::new().label(t("add.mode_download")),
                        Tab::new().label(t("add.mode_existing")),
                        Tab::new().label(t("installs.detect")),
                    ])
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        this.mode = Mode::ALL[*index];
                        this.error = None;
                        this.offer_existing = false;
                        cx.notify();
                    })),
            )
            .when(self.mode == Mode::Download, |el| {
                el.child(self.download_fields(cx))
            })
            .map(|el| match self.mode {
                Mode::Detect => el.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(text!(id = "add-detect-hint", t("add.detect_hint"))),
                ),
                Mode::Download | Mode::Existing => el.child(self.folder_field(cx)),
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("add-cancel")
                            .label(t("add.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("add-confirm")
                            .primary()
                            .label(confirm_label)
                            .loading(self.checking)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}

impl AddInstall {
    fn download_fields(&self, cx: &Context<'_, Self>) -> AnyElement {
        let region_index = Region::ALL.iter().position(|region| *region == self.region);
        let regions = RadioGroup::horizontal("add-region")
            .children(Region::ALL.map(region_name))
            .selected_index(region_index)
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.region = Region::ALL[*index];
                cx.notify();
            }));

        let packs = h_flex()
            .gap_4()
            .flex_wrap()
            .children(VoicePack::ALL.map(|pack| {
                Checkbox::new(SharedString::from(format!("voice-{}", pack.code())))
                    .label(voice_pack_name(pack))
                    .checked(self.voice_packs.contains(&pack))
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        this.voice_packs.retain(|chosen| *chosen != pack);
                        if *on {
                            this.voice_packs.push(pack);
                        }

                        cx.notify();
                    }))
            }));

        v_flex()
            .gap_4()
            .child(field(
                "add-region-group",
                t("add.region"),
                None,
                regions.into_any_element(),
                cx,
            ))
            .child(field(
                "add-voice-group",
                t("add.voice_packs"),
                None,
                packs.into_any_element(),
                cx,
            ))
            .into_any_element()
    }

    fn folder_field(&self, cx: &Context<'_, Self>) -> AnyElement {
        let hint = match self.mode {
            Mode::Download => t("add.folder_hint_download"),
            Mode::Existing | Mode::Detect => t("add.folder_hint_existing"),
        };

        let row = h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .child(Input::new(&self.folder).aria_label(t("add.folder"))),
            )
            .child(
                Button::new("add-browse")
                    .icon(IconName::FolderOpen)
                    .label(t("add.browse"))
                    .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx))),
            );

        v_flex()
            .gap_1()
            .child(field(
                "add-folder-group",
                t("add.folder"),
                None,
                row.into_any_element(),
                cx,
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(text!(hint)),
            )
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .id("add-error")
                        .role(Role::Alert)
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(text!(error)),
                )
            })
            .when(self.offer_existing, |el| {
                el.child(
                    Button::new("add-use-existing")
                        .small()
                        .label(t("add.use_existing"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.mode = Mode::Existing;
                            this.confirm(window, cx);
                        })),
                )
            })
            .into_any_element()
    }
}

pub(super) fn voice_pack_name(pack: VoicePack) -> String {
    match pack {
        VoicePack::Chinese => t("voice.chinese"),
        VoicePack::EnglishUs => t("voice.english"),
        VoicePack::Japanese => t("voice.japanese"),
        VoicePack::Korean => t("voice.korean"),
    }
}

/// Opens the dialog over the window.
pub(crate) fn open(
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }

    let panel = cx.new(|cx| AddInstall::new(store, games, window, cx));
    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.title(t("add.title")).w(width).child(panel.clone())
    });
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn game_folder(parent: &Path) -> PathBuf {
        let folder = parent.join("game");
        fs::create_dir_all(folder.join("GenshinImpact_Data")).expect("data");
        fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
        folder
    }

    #[test]
    fn a_download_refuses_a_folder_holding_an_install() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        let refused = check_folder(Mode::Download, &folder, Region::Global, &[]);
        assert!(matches!(refused, Err(Refusal::HoldsInstall)), "{refused:?}");
    }

    #[test]
    fn a_download_refuses_a_folder_holding_other_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join("thesis.docx"), b"").expect("file");
        let refused = check_folder(Mode::Download, dir.path(), Region::Global, &[]);
        assert!(
            matches!(refused, Err(Refusal::Game(GameError::NotEmpty(_)))),
            "{refused:?}"
        );
    }

    #[test]
    fn a_folder_listed_under_another_spelling_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        fs::create_dir(dir.path().join("other")).expect("other");
        let spelled = dir.path().join("other").join("..").join("game");

        let refused = check_folder(Mode::Existing, &spelled, Region::Global, &[folder]);
        assert!(matches!(refused, Err(Refusal::Listed)), "{refused:?}");
    }

    #[test]
    fn the_canonical_folder_is_what_gets_saved() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        fs::create_dir(dir.path().join("other")).expect("other");
        let spelled = dir.path().join("other").join("..").join("game");

        let (saved, region) =
            check_folder(Mode::Existing, &spelled, Region::Cn, &[]).expect("adopts");
        assert_eq!(saved, folder.canonicalize().expect("canonical"), "folder");
        assert_eq!(region, Region::Global, "region read from the folder");

        let fresh = dir.path().join("fresh");
        let (saved, _) = check_folder(Mode::Download, &fresh, Region::Global, &[]).expect("ok");
        assert_eq!(saved, fresh.canonicalize().expect("created"), "download");
    }
}
