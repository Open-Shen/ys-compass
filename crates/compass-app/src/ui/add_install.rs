//! Collapse's install flow: an install already there, the folder, the voice packs, then the space.

use std::path::{Path, PathBuf};

use compass_core::game::{self, GameError, VoicePack};
use compass_core::hyp::{BuildManifest, Region};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, PathPromptOptions, Role, SharedString, Task, Window, div,
    text,
};
use tokio::sync::oneshot;

use super::components::{DialogTheme, PillButton, dialog_shell};
use super::errors::game_error_text;
use super::launcher_settings::storable;
use super::play::gigabytes;
use super::tokens;
use crate::games::{
    Games, JobKind, add_install, is_listed, locate_install, region_code, selected_region,
    shown_install,
};
use crate::i18n::{t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;

pub(super) const DIALOG_REM: f32 = 32.;

/// How a folder is taken on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// A fresh download into it.
    Download,
    /// It already holds the game, used as it is.
    Existing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// Looking for an install of the region another launcher left on this computer.
    Detecting,
    /// The folder holds the region's game; the prefix is the one another launcher ran it in.
    Existing {
        folder: PathBuf,
        prefix: Option<PathBuf>,
    },
    Folder,
    Voice,
    Confirm,
}

/// The download's size and the folder's free space, in bytes, while they're read.
#[derive(Clone, Copy, Debug, Default)]
enum Space {
    #[default]
    Reading,
    Unknown,
    Known {
        needed: u64,
        free: Option<u64>,
    },
}

pub(crate) struct AddInstall {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    region: Region,
    step: Step,
    voice_packs: Vec<VoicePack>,
    /// The checked folder a download goes into.
    folder: Option<PathBuf>,
    space: Space,
    error: Option<String>,
    checking: bool,
    work: Option<Task<()>>,
    fetch: Option<RuntimeTask<()>>,
}

impl AddInstall {
    fn new(store: Entity<SettingsStore>, games: Entity<Games>, cx: &mut Context<'_, Self>) -> Self {
        let region = selected_region(&store.read(cx).settings().launcher);
        let found = games.update(cx, |games, cx| games.detect(region, cx));
        let work = cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                this.step = match found {
                    Some((folder, prefix)) => Step::Existing { folder, prefix },
                    None => Step::Folder,
                };
                cx.notify();
            })
            .ok();
        });

        Self {
            store,
            games,
            region,
            step: Step::Detecting,
            voice_packs: vec![VoicePack::EnglishUs],
            folder: None,
            space: Space::Reading,
            error: None,
            checking: false,
            work: Some(work),
            fetch: None,
        }
    }

    fn default_folder(&self, cx: &App) -> PathBuf {
        let store = self.store.read(cx);
        let listed: Vec<_> = store
            .settings()
            .installs
            .iter()
            .map(|install| install.folder.clone())
            .collect();
        default_folder(&store.data_dir().join("games"), self.region, &listed)
    }

    fn locate(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("add.locate_prompt").into()),
        });

        self.work = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            this.update(cx, |this, cx| this.check(path, cx)).ok();
        }));
    }

    /// Checks the folder off the UI thread, then moves on to the voice packs or the install in it.
    fn check(&mut self, folder: PathBuf, cx: &mut Context<'_, Self>) {
        let listed: Vec<_> = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .map(|install| install.folder.clone())
            .collect();
        let region = self.region;
        let checked = cx.background_spawn(async move {
            check_folder(Mode::Download, &folder, region, &listed)
                .map_err(|refusal| (refusal, folder))
        });
        self.checking = true;
        self.error = None;
        cx.notify();

        self.work = Some(cx.spawn(async move |this, cx| {
            let checked = checked.await;
            this.update(cx, |this, cx| {
                this.checking = false;
                match checked {
                    Ok((folder, _)) => {
                        this.folder = Some(folder);
                        this.step = Step::Voice;
                    }
                    Err((Refusal::HoldsInstall, folder)) => {
                        this.step = Step::Existing { folder, prefix: None };
                    }
                    Err((refusal, _)) => {
                        tracing::debug!("refused the folder: {refusal:?}");
                        this.error = Some(refusal_text(&refusal));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn read_space(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };

        self.space = Space::Reading;
        let (client, region, packs) = (
            self.games.read(cx).client().clone(),
            self.region,
            self.voice_packs.clone(),
        );
        let (sender, receiver) = oneshot::channel();
        self.fetch = Some(runtime::spawn(cx, async move {
            let needed = async {
                let branches = client.branches(region).await.ok()?;
                let build = client.build(region, &branches.main, None).await.ok()?;
                download_size(&build.manifests, &packs)
            };
            sender.send(needed.await).ok();
        }));

        self.work = Some(cx.spawn(async move |this, cx| {
            let needed = receiver.await.ok().flatten();
            let free = cx
                .background_spawn(async move { free_space(&folder) })
                .await;
            this.update(cx, |this, cx| {
                this.space = match needed {
                    Some(needed) => Space::Known { needed, free },
                    None => Space::Unknown,
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Lists the new install, starts a download's job and closes the dialog.
    fn finish(
        &mut self,
        mode: Mode,
        folder: PathBuf,
        prefix: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (region, voice_packs) = (self.region, self.voice_packs.clone());
        let install = self.store.update(cx, |store, cx| {
            let mut added = None;
            store.update_settings(
                |settings| {
                    added = Some(match mode {
                        Mode::Download => add_install(settings, folder, region, voice_packs),
                        Mode::Existing => locate_install(settings, None, folder, region, prefix),
                    });
                },
                cx,
            );

            added
        });

        #[cfg(windows)]
        if let Some(install) = install.as_ref().filter(|_| mode == Mode::Existing) {
            crate::games::lock_listed(vec![install.folder.clone()], cx);
        }

        if let Some(install) = install.filter(|_| mode == Mode::Download) {
            self.games.update(cx, |games, cx| {
                games.start_job(&install, JobKind::Install, cx);
            });
        }

        window.close_dialog(cx);
    }

    fn use_found(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Step::Existing { folder, prefix } = self.step.clone() {
            self.use_existing(folder, prefix, window, cx);
        }
    }

    /// Adopts a folder that holds the game, checking it off the UI thread first.
    fn use_existing(
        &mut self,
        folder: PathBuf,
        prefix: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let listed: Vec<_> = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .map(|install| install.folder.clone())
            .collect();
        let region = self.region;
        let checked =
            cx.background_spawn(
                async move { check_folder(Mode::Existing, &folder, region, &listed) },
            );
        self.checking = true;
        self.error = None;
        cx.notify();

        self.work = Some(cx.spawn_in(window, async move |this, cx| {
            let checked = checked.await;
            this.update_in(cx, |this, window, cx| {
                this.checking = false;
                match checked {
                    Ok((folder, found)) if found == region => {
                        this.finish(Mode::Existing, folder, prefix, window, cx);
                    }
                    Ok(_) => this.error = Some(t("add.other_region")),
                    Err(refusal) => this.error = Some(refusal_text(&refusal)),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Collapse's "Insufficient Disk Space" is an Error dialog; every other step is plain.
    fn theme(&self) -> DialogTheme {
        match (&self.step, self.space) {
            (Step::Confirm, Space::Known { needed, free: Some(free) }) if free < needed => {
                DialogTheme::Error
            }
            _ => DialogTheme::Informational,
        }
    }

    fn title(&self) -> String {
        match self.step {
            Step::Detecting | Step::Folder => t("add.folder_title"),
            Step::Existing { .. } => t("add.existing_title"),
            Step::Voice => t("add.voice_title"),
            Step::Confirm => match self.space {
                Space::Known { needed, free: Some(free) } if free < needed => {
                    t("add.no_space_title")
                }
                _ => t("add.confirm_title"),
            },
        }
    }

    /// The command bar of the current step; `this` is the flow's own entity.
    fn buttons(&self, this: &Entity<Self>) -> AnyElement {
        let cancel = PillButton::standard("add-cancel", t("add.cancel"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        let on = |action: fn(&mut Self, &mut Window, &mut Context<'_, Self>)| {
            let this = this.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                this.update(cx, |flow, cx| action(flow, window, cx));
            }
        };
        let busy = self.checking;
        let gate = |button: PillButton, enabled: bool, action| {
            if enabled {
                button.on_click(on(action))
            } else {
                button.disabled()
            }
        };
        let locate = |button: PillButton| gate(button, !busy, Self::locate);

        let actions: Vec<PillButton> = match &self.step {
            Step::Detecting => Vec::new(),
            Step::Existing { .. } => vec![
                gate(
                    PillButton::accent("add-use-existing", t("add.use_existing")).compact(),
                    !busy,
                    Self::use_found,
                ),
                gate(
                    PillButton::standard("add-keep-installing", t("add.keep_installing")),
                    !busy,
                    |flow, _, cx| {
                        flow.step = Step::Folder;
                        flow.error = None;
                        cx.notify();
                    },
                ),
            ],
            Step::Folder => vec![
                gate(
                    PillButton::accent("add-default-folder", t("add.use_default")).compact(),
                    !busy,
                    |flow, _, cx| {
                        let folder = flow.default_folder(cx);
                        flow.check(folder, cx);
                    },
                ),
                locate(PillButton::standard("add-locate", t("add.locate"))),
            ],
            Step::Voice => vec![gate(
                PillButton::accent("add-next", t("add.next")).compact(),
                !self.voice_packs.is_empty(),
                |flow, _, cx| {
                    flow.step = Step::Confirm;
                    flow.read_space(cx);
                },
            )],
            Step::Confirm => {
                let fits = match self.space {
                    Space::Known { needed, free: Some(free) } => free >= needed,
                    Space::Known { free: None, .. } | Space::Unknown => true,
                    Space::Reading => false,
                };
                vec![
                    gate(
                        PillButton::accent("add-install", t("add.install")).compact(),
                        fits,
                        |flow, window, cx| {
                            if let Some(folder) = flow.folder.clone() {
                                flow.finish(Mode::Download, folder, None, window, cx);
                            }
                        },
                    ),
                    PillButton::standard("add-back", t("add.back")).on_click(on(|flow, _, cx| {
                        flow.step = Step::Voice;
                        cx.notify();
                    })),
                ]
            }
        };

        h_flex()
            .gap(tokens::BUTTON_GAP)
            .children(actions)
            .child(cancel)
            .into_any_element()
    }

    fn voice_rows(&self, cx: &Context<'_, Self>) -> AnyElement {
        v_flex()
            .id("add-voice-packs")
            .role(Role::Group)
            .aria_label(t("add.voice_packs"))
            .gap(tokens::BUTTON_GAP)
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
            }))
            .into_any_element()
    }

    fn summary(&self, cx: &App) -> AnyElement {
        let palette = tokens::palette(cx);
        let folder = self
            .folder
            .as_ref()
            .map_or_else(String::new, |folder| folder.display().to_string());
        let packs = self
            .voice_packs
            .iter()
            .map(|pack| voice_pack_name(*pack))
            .collect::<Vec<_>>()
            .join(", ");
        let (needed, free) = match self.space {
            Space::Reading => (t("add.space_reading"), t("add.space_reading")),
            Space::Unknown => (t("add.space_unknown"), t("add.space_unknown")),
            Space::Known { needed, free } => (
                tf("add.gigabytes", &[("size", &gigabytes(needed))]),
                free.map_or_else(
                    || t("add.space_unknown"),
                    |free| tf("add.gigabytes", &[("size", &gigabytes(free))]),
                ),
            ),
        };
        let short = match self.space {
            Space::Known { needed, free: Some(free) } if free < needed => Some(tf(
                "add.no_space",
                &[("free", &gigabytes(free)), ("needed", &gigabytes(needed))],
            )),
            _ => None,
        };
        let row = |id: &'static str, label: String, value: String| {
            h_flex()
                .id(id)
                .role(Role::Group)
                .aria_label(format!("{label}: {value}"))
                .gap(tokens::CARD_PAD)
                .child(
                    div()
                        .w_1_3()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(value))
        };

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .child(row("add-summary-folder", t("add.folder"), folder))
            .child(row("add-summary-voice", t("add.voice_packs"), packs))
            .child(row("add-summary-size", t("add.required_space"), needed))
            .child(row("add-summary-free", t("add.free_space"), free))
            .when_some(short, |el, short| {
                el.child(
                    div()
                        .id("add-no-space")
                        .role(Role::Alert)
                        .text_color(palette.critical)
                        .child(text!(short)),
                )
            })
            .into_any_element()
    }
}

/// Why the folder can't be added.
#[derive(Debug)]
enum Refusal {
    Listed,
    /// A download into a folder that already holds an install, which can be used as it is.
    HoldsInstall,
    OtherRegion,
    Game(GameError),
}

fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Listed => t("add.already_listed"),
        Refusal::HoldsInstall => t("add.holds_install"),
        Refusal::OtherRegion => t("add.other_region"),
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
            let others = game::OtherInstalls::new(listed.to_vec());
            install.check_fresh(&others).map_err(Refusal::Game)?;
            install
        }
        Mode::Existing => game::Install::open(folder).map_err(Refusal::Game)?,
    };

    if is_listed(listed, install.folder()) {
        return Err(Refusal::Listed);
    }

    Ok((install.folder().to_owned(), install.region()))
}

/// The canonical folder Change Game Location saves, unless another install or region claims it.
fn check_relocation(folder: &Path, region: Region, others: &[PathBuf]) -> Result<PathBuf, Refusal> {
    let folder = dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    if is_listed(others, &folder) {
        return Err(Refusal::Listed);
    }

    match game::Install::open(&folder) {
        Ok(install) if install.region() != region => Err(Refusal::OtherRegion),
        _ => Ok(folder),
    }
}

/// `games/<region>`, or `games/<region>-2` and on when an install already lists it.
fn default_folder(games_dir: &Path, region: Region, listed: &[PathBuf]) -> PathBuf {
    let code = region_code(region);
    let taken = |folder: &Path| {
        let canonical = dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
        is_listed(listed, &canonical)
    };
    let mut folder = games_dir.join(code);
    let mut number = 1;
    while taken(&folder) {
        number += 1;
        folder = games_dir.join(format!("{code}-{number}"));
    }

    folder
}

/// What the game and `packs` unpack to, or `None` when the build lacks one of them.
fn download_size(manifests: &[BuildManifest], packs: &[VoicePack]) -> Option<u64> {
    let manifests = game::select_manifests(manifests, packs).ok()?;
    let total = manifests
        .iter()
        .map(|manifest| manifest.stats.uncompressed_size)
        .fold(0, u64::saturating_add);

    Some(total)
}

/// Free bytes on the folder's volume, or `None` when the volume reports no size.
fn free_space(folder: &Path) -> Option<u64> {
    // Asking for every byte there is makes the space check report what's actually free.
    match game::check_space(folder, u64::MAX) {
        Err(GameError::NoSpace { available, .. }) => Some(available),
        _ => None,
    }
}

impl Render for AddInstall {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let body = match &self.step {
            Step::Detecting => text!(t("add.detecting")).into_any_element(),
            Step::Existing { folder, .. } => {
                text!(tf("add.existing_message", &[("folder", &folder.display())]))
                    .into_any_element()
            }
            Step::Folder => v_flex()
                .gap(tokens::BUTTON_GAP)
                .child(text!(t("add.folder_message")))
                .child(
                    div()
                        .text_size(tokens::TEXT_CAPTION)
                        .text_color(palette.text_secondary)
                        .child(text!(tf(
                            "add.default_folder",
                            &[("folder", &self.default_folder(cx).display())]
                        ))),
                )
                .into_any_element(),
            Step::Voice => v_flex()
                .gap(tokens::CARD_PAD)
                .child(text!(t("add.voice_message")))
                .child(self.voice_rows(cx))
                .into_any_element(),
            Step::Confirm => self.summary(cx),
        };

        v_flex()
            .id("add-install")
            .gap(tokens::CARD_PAD)
            .child(body)
            .when(self.checking, |el| {
                el.child(
                    div()
                        .id("add-checking")
                        .role(Role::Status)
                        .text_color(palette.text_secondary)
                        .child(text!(t("add.checking"))),
                )
            })
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .id("add-error")
                        .role(Role::Alert)
                        .text_color(palette.critical)
                        .child(text!(error)),
                )
            })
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

/// Opens the flow for a new install of the region on show, while no install is on show.
pub(crate) fn open(
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    window: &mut Window,
    cx: &mut App,
) {
    let shown = shown_install(store.read(cx).settings()).is_some();
    if shown || window.has_active_dialog(cx) {
        return;
    }

    let flow = cx.new(|cx| AddInstall::new(store, games, cx));
    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let state = flow.read(cx);
        let (title, buttons) = (state.title(), state.buttons(&flow));
        dialog_shell(
            dialog.w(width),
            state.theme(),
            title,
            flow.clone(),
            buttons,
            cx,
        )
    });
}

/// Collapse's Change Game Location: re-points the install on show at a picked folder.
///
/// What the last launch left in the old folder goes back first, or the install stays put.
pub(crate) fn change_location(
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    window: &mut Window,
    cx: &mut App,
) {
    let settings = store.read(cx).settings();
    let region = selected_region(&settings.launcher);
    let target = shown_install(settings).map(|install| install.id.clone());
    let others: Vec<_> = settings
        .installs
        .iter()
        .filter(|install| Some(&install.id) != target.as_ref())
        .map(|install| install.folder.clone())
        .collect();
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t("add.locate_prompt").into()),
    });

    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let checked = if storable(&folder) {
                cx.background_spawn(async move { check_relocation(&folder, region, &others) })
                    .await
                    .map_err(|refusal| refusal_text(&refusal))
            } else {
                Err(t("settings.path_not_utf8"))
            };

            cx.update(|window, cx| match (checked, target) {
                (Ok(folder), Some(target)) => games.update(cx, |games, cx| {
                    games.relocate(&target, folder, region, cx);
                }),
                (Ok(folder), None) => {
                    #[cfg(windows)]
                    let listed = folder.clone();
                    store.update(cx, |store, cx| {
                        store.update_settings(
                            |settings| {
                                locate_install(settings, None, folder, region, None);
                            },
                            cx,
                        );
                    });
                    #[cfg(windows)]
                    crate::games::lock_listed(vec![listed], cx);
                }
                (Err(refusal), _) => window.push_notification(Notification::error(refusal), cx),
            })
            .ok();
        })
        .detach();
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
    fn a_new_location_takes_any_folder_another_install_doesnt_list() {
        let dir = tempfile::tempdir().expect("temp dir");
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).expect("empty");
        let moved = check_relocation(&empty, Region::Global, &[]).expect("an empty folder");
        assert_eq!(
            moved,
            dunce::canonicalize(&empty).expect("canonical"),
            "empty"
        );

        let game = game_folder(dir.path());
        let moved = check_relocation(&game, Region::Global, &[]).expect("the region's game");
        assert_eq!(
            moved,
            dunce::canonicalize(&game).expect("canonical"),
            "game"
        );

        let refused = check_relocation(&empty, Region::Global, std::slice::from_ref(&empty));
        assert!(matches!(refused, Err(Refusal::Listed)), "{refused:?}");
    }

    #[test]
    fn a_new_location_refuses_another_regions_game() {
        let dir = tempfile::tempdir().expect("temp dir");
        let game = game_folder(dir.path());
        let refused = check_relocation(&game, Region::Cn, &[]);
        assert!(matches!(refused, Err(Refusal::OtherRegion)), "{refused:?}");
    }

    fn manifest(field: &str, size: u64) -> BuildManifest {
        let json = serde_json::json!({
            "category_id": "1",
            "matching_field": field,
            "manifest": { "id": "m" },
            "chunk_download": { "url_prefix": "" },
            "manifest_download": { "url_prefix": "" },
            "stats": { "compressed_size": "1", "uncompressed_size": size.to_string() },
        });
        serde_json::from_value(json).expect("a well formed manifest")
    }

    #[test]
    fn the_download_size_counts_the_game_and_only_the_picked_packs() {
        let manifests = [
            manifest("game", 70),
            manifest("ja-jp", 9),
            manifest("en-us", 8),
        ];

        assert_eq!(
            download_size(&manifests, &[VoicePack::Japanese]),
            Some(79),
            "one pack"
        );
        assert_eq!(download_size(&manifests, &[]), Some(70), "no packs");
        assert_eq!(
            download_size(&manifests, &[VoicePack::Korean]),
            None,
            "a pack the build lacks"
        );
    }

    #[test]
    fn the_default_folder_skips_the_ones_installs_list() {
        let dir = tempfile::tempdir().expect("temp dir");
        let games = dir.path().join("games");
        let first = games.join("global");
        let second = games.join("global-2");
        fs::create_dir_all(&first).expect("first");
        fs::create_dir_all(&second).expect("second");

        assert_eq!(
            default_folder(&games, Region::Global, &[]),
            first,
            "none listed"
        );
        assert_eq!(
            default_folder(&games, Region::Global, std::slice::from_ref(&first)),
            second,
            "first listed"
        );
        assert_eq!(
            default_folder(&games, Region::Global, &[first.clone(), second]),
            games.join("global-3"),
            "both listed"
        );
        assert_eq!(
            default_folder(&games, Region::Cn, &[first]),
            games.join("cn"),
            "another region"
        );
    }

    #[test]
    fn the_canonical_folder_is_what_gets_saved() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        fs::create_dir(dir.path().join("other")).expect("other");
        let spelled = dir.path().join("other").join("..").join("game");

        let (saved, region) =
            check_folder(Mode::Existing, &spelled, Region::Cn, &[]).expect("adopts");
        assert_eq!(
            saved,
            dunce::canonicalize(folder).expect("canonical"),
            "folder"
        );
        assert_eq!(region, Region::Global, "region read from the folder");

        let fresh = dir.path().join("fresh");
        let (saved, _) = check_folder(Mode::Download, &fresh, Region::Global, &[]).expect("ok");
        assert_eq!(
            saved,
            dunce::canonicalize(&fresh).expect("created"),
            "download"
        );
    }
}
