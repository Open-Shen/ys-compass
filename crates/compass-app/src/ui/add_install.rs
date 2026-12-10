//! The Add an install dialog: download a new install, or use a folder that already holds one.

use std::path::PathBuf;

use anyhow::Result;
use compass_core::game::{self, VoicePack};
use compass_core::hyp::Region;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, PathPromptOptions, Role, SharedString, Window, div, text};

use crate::games::{Games, JobKind, new_install, region_name};
use crate::i18n::t;
use crate::store::SettingsStore;

const DIALOG_REM: f32 = 32.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Download,
    Existing,
}

impl Mode {
    const ALL: [Self; 2] = [Self::Download, Self::Existing];
}

pub(crate) struct AddInstall {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    mode: Mode,
    region: Region,
    voice_packs: Vec<VoicePack>,
    folder: Entity<InputState>,
    error: Option<String>,
    checking: bool,
}

impl AddInstall {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self {
            store,
            games,
            mode: Mode::Download,
            region: Region::Global,
            voice_packs: vec![VoicePack::EnglishUs],
            folder: cx
                .new(|cx| InputState::new(window, cx).placeholder(t("add.folder_placeholder"))),
            error: None,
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
        let typed = self.folder.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            self.error = Some(t("add.folder_missing"));
            cx.notify();
            return;
        }

        let folder = PathBuf::from(typed);
        if self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .any(|install| install.folder == folder)
        {
            self.error = Some(t("add.already_listed"));
            cx.notify();
            return;
        }

        let (mode, region) = (self.mode, self.region);
        let checked = cx.background_spawn(async move { check_folder(mode, &folder, region) });
        self.checking = true;
        self.error = None;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let checked = checked.await;
            this.update_in(cx, |this, window, cx| {
                this.checking = false;
                match checked {
                    Ok((folder, region)) => {
                        this.add(folder, region, cx);
                        window.close_dialog(cx);
                    }
                    Err(error) => {
                        this.error = Some(format!("{error:#}"));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn add(&mut self, folder: PathBuf, region: Region, cx: &mut Context<'_, Self>) {
        let voice_packs = match self.mode {
            Mode::Download => self.voice_packs.clone(),
            Mode::Existing => Vec::new(),
        };

        let install = self.store.update(cx, |store, cx| {
            let install = new_install(&store.settings().installs, folder, region, voice_packs);
            let added = install.clone();
            store.update_installs(|installs| installs.push(added), cx);
            install
        });

        if self.mode == Mode::Download {
            self.games.update(cx, |games, cx| {
                games.start_job(&install, JobKind::Install, cx);
            });
        }
    }
}

/// Runs the folder guard: a writable target for a download, an install for an existing folder.
fn check_folder(mode: Mode, folder: &std::path::Path, region: Region) -> Result<(PathBuf, Region)> {
    let install = match mode {
        Mode::Download => {
            let install = game::Install::prepare(folder, region)?;
            install.check_target()?;
            install
        }
        Mode::Existing => game::Install::open(folder)?,
    };

    Ok((folder.to_owned(), install.region()))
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
                    ])
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        this.mode = Mode::ALL[*index];
                        this.error = None;
                        cx.notify();
                    })),
            )
            .when(self.mode == Mode::Download, |el| {
                el.child(self.download_fields(cx))
            })
            .child(self.folder_field(cx))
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
            .child(labelled(
                "add-region-group",
                t("add.region"),
                regions.into_any_element(),
            ))
            .child(labelled(
                "add-voice-group",
                t("add.voice_packs"),
                packs.into_any_element(),
            ))
            .into_any_element()
    }

    fn folder_field(&self, cx: &Context<'_, Self>) -> AnyElement {
        let hint = match self.mode {
            Mode::Download => t("add.folder_hint_download"),
            Mode::Existing => t("add.folder_hint_existing"),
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
            .child(labelled(
                "add-folder-group",
                t("add.folder"),
                row.into_any_element(),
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
            .into_any_element()
    }
}

fn labelled(id: &'static str, label: String, control: AnyElement) -> AnyElement {
    v_flex()
        .id(id)
        .role(Role::Group)
        .aria_label(label.clone())
        .gap_2()
        .child(
            div()
                .text_sm()
                .child(gpui_kit::Text::new_inaccessible(label.into())),
        )
        .child(control)
        .into_any_element()
}

fn voice_pack_name(pack: VoicePack) -> String {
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
