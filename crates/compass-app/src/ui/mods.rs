//! The Mods page: the client patch, the GM panel and the library's mods, each toggled per install.

use std::slice;

use compass_core::game::Version;
use compass_core::mods::{
    CompanionStart, InstallMods, Mod, ModId, ModLibrary, ModsError, Target, plan,
};
use compass_core::openshen::gm::{self, Panel};
use compass_core::openshen::{Edition, ServerMode, swap};
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, Role, SharedString, Subscription, Task, Text, Window,
    div, text,
};
use tracing::warn;

use super::add_install::DIALOG_REM;
use super::add_mod::{self, Saving};
use super::components::{
    DialogTheme, Glyph, InfoBar, PillButton, Severity, ToggleSwitch, dialog_shell, section,
};
use super::home::server_mode_name;
use super::play::percent;
use super::tokens;
use crate::games::{self, Games, GmDownload};
use crate::i18n::{self, t, tf};
use crate::store::SettingsStore;

/// Why the enabled mods leave no room for one more.
#[derive(Debug, PartialEq, Eq)]
enum Conflict {
    /// Two mods would load under one proxy name.
    Proxy { name: String, holder: String },
    /// Two companions would both start the game.
    Wrapping { holder: String },
}

/// A message over the sections until it's closed or the install changes.
struct Notice {
    severity: Severity,
    title: String,
    message: String,
}

/// Official for the Official mode and for a mode this version can't read, so both get the notice.
fn target(mode: Option<ServerMode>) -> Target {
    match mode {
        Some(ServerMode::Official) | None => Target::Official,
        Some(ServerMode::Offline | ServerMode::Hosted | ServerMode::LocalServer) => {
            Target::OpenShen
        }
    }
}

/// Why `candidate` can't join the enabled mods on either target, naming the enabled holder.
fn conflict(library: &[Mod], enabled: &[ModId], candidate: &ModId) -> Option<Conflict> {
    let listed = |id: &ModId| library.iter().find(|loaded| loaded.id == *id);
    let adding = listed(candidate)?;
    if wraps_the_game(adding)
        && let Some(holder) = enabled
            .iter()
            .filter(|id| *id != candidate)
            .filter_map(listed)
            .find(|loaded| wraps_the_game(loaded))
    {
        return Some(Conflict::Wrapping { holder: holder.manifest.name.clone() });
    }

    // Planned with the candidate last, so the holder a proxy conflict names is an enabled mod.
    let mut would_be: Vec<Mod> = library
        .iter()
        .filter(|loaded| loaded.id != *candidate && enabled.contains(&loaded.id))
        .cloned()
        .collect();
    would_be.push(adding.clone());

    [Target::Official, Target::OpenShen]
        .into_iter()
        .find_map(|target| match plan(&would_be, target) {
            Err(ModsError::ProxyConflict { name, holder, .. }) => {
                Some(Conflict::Proxy { name, holder })
            }
            _ => None,
        })
}

fn wraps_the_game(loaded: &Mod) -> bool {
    loaded
        .manifest
        .companion
        .as_ref()
        .is_some_and(|companion| companion.start == CompanionStart::Wrapping)
}

/// Does anything in the mod load on `target`?
pub(super) fn loads_on(loaded: &Mod, target: Target) -> bool {
    plan(slice::from_ref(loaded), target).is_ok_and(|planned| planned.skipped.is_empty())
}

pub(crate) struct ModsPage {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    install: Option<InstallId>,
    library: ModLibrary,
    mods: Vec<Mod>,
    /// Has the library been listed once? Until then the page doesn't claim it's empty.
    listed: bool,
    list_failed: bool,
    /// The mod a toggle left off, with the reason under its row.
    refused: Option<(ModId, String)>,
    notice: Option<Notice>,
    listing: Option<Task<()>>,
    /// The game version on disk, for the GM panel row.
    version: Option<Version>,
    /// Editions whose kept client patch Compass didn't download.
    manual_clients: Vec<Edition>,
    reading: Option<Task<()>>,
    _store: Subscription,
    _games: Subscription,
}

impl ModsPage {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        install: Option<InstallId>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let library = ModLibrary::new(store.read(cx).data_dir());
        let observed = cx.observe(&store, |_, _, cx| cx.notify());
        let downloads = cx.observe(&games, |_, _, cx| cx.notify());
        let mut page = Self {
            store,
            games,
            install,
            library,
            mods: Vec::new(),
            listed: false,
            list_failed: false,
            refused: None,
            notice: None,
            listing: None,
            version: None,
            manual_clients: Vec::new(),
            reading: None,
            _store: observed,
            _games: downloads,
        };

        page.refresh(cx);
        page.read_version(cx);

        page
    }

    pub(crate) fn select_install(
        &mut self,
        install: Option<InstallId>,
        cx: &mut Context<'_, Self>,
    ) {
        self.install = install;
        self.refused = None;
        self.notice = None;
        self.read_version(cx);
    }

    /// Reads the game version and which kept Open Shen parts were placed by hand.
    pub(super) fn read_version(&mut self, cx: &mut Context<'_, Self>) {
        let folder = self.install(cx).map(|install| install.folder.clone());
        let data_dir = self.store.read(cx).data_dir().to_owned();
        let read = cx.background_spawn(async move {
            let version = folder.as_deref().and_then(games::game_version);
            let manual = [Edition::Patch, Edition::Offline]
                .into_iter()
                .filter(|edition| swap::is_manual(&data_dir, *edition))
                .collect();

            (version, manual)
        });

        self.version = None;
        self.games.update(cx, Games::read_gm_manual);
        self.reading = Some(cx.spawn(async move |page, cx| {
            let (version, manual) = read.await;
            page.update(cx, |page, cx| {
                page.version = version;
                page.manual_clients = manual;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Lists the library again, off the UI thread.
    pub(super) fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let library = self.library.clone();
        let listed = cx.background_spawn(async move { library.list() });
        self.listing = Some(cx.spawn(async move |page, cx| {
            let listed = listed.await;
            page.update(cx, |page, cx| {
                page.listed = true;
                page.list_failed = listed.is_err();
                match listed {
                    Ok(mods) => page.mods = mods,
                    Err(error) => warn!("can't list the mod library: {error}"),
                }

                cx.notify();
            })
            .ok();
        }));
    }

    /// Shows `message` over the sections, replacing the last one.
    pub(super) fn show_notice(
        &mut self,
        severity: Severity,
        title: String,
        message: String,
        cx: &mut Context<'_, Self>,
    ) {
        self.notice = Some(Notice { severity, title, message });
        cx.notify();
    }

    fn show_error(&mut self, message: String, cx: &mut Context<'_, Self>) {
        self.show_notice(Severity::Error, t("mods.error_title"), message, cx);
    }

    fn install<'a>(&self, cx: &'a App) -> Option<&'a Install> {
        let id = self.install.as_ref()?;
        let installs = &self.store.read(cx).settings().installs;

        installs.iter().find(|install| install.id == *id)
    }

    fn disable(&mut self, id: &ModId, cx: &mut Context<'_, Self>) {
        self.refused = None;
        if let Some(install) = self.install.clone() {
            change_mods(&self.store, &install, |mods| disable_in(mods, id), cx);
        }
    }

    /// Leaves the mod off on a conflict, and asks first on an official install.
    fn enable(&mut self, id: ModId, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.refused = None;
        let Some(install) = self.install(cx) else {
            return;
        };

        let Lenient::Known(mods) = &install.mods else {
            return;
        };

        let install_id = install.id.clone();
        let target = target(install.server_mode.known().copied());
        if let Some(conflict) = conflict(&self.mods, &mods.enabled, &id) {
            let reason = match conflict {
                Conflict::Proxy { name, holder } => {
                    tf("mods.conflict", &[("holder", &holder), ("name", &name)])
                }
                Conflict::Wrapping { holder } => {
                    tf("mods.wrapping_conflict", &[("holder", &holder)])
                }
            };
            self.refused = Some((id, reason));
            cx.notify();
            return;
        }

        if target == Target::Official && !mods.ban_risk_accepted {
            self.ask_ban_risk(install_id, id, window, cx);
            return;
        }

        change_mods(&self.store, &install_id, |mods| enable_in(mods, &id), cx);
    }

    /// The notice before the first mod on an official install; accepting is kept per install.
    fn ask_ban_risk(
        &self,
        install: InstallId,
        id: ModId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let store = self.store.clone();
        let width = window.rem_size() * DIALOG_REM;
        window.open_dialog(cx, move |dialog, _, cx| {
            let (store, install, id) = (store.clone(), install.clone(), id.clone());
            let accept = PillButton::standard("mods-ban-confirm", t("mods.ban_confirm")).on_click(
                move |_, window, cx| {
                    change_mods(
                        &store,
                        &install,
                        |mods| {
                            mods.ban_risk_accepted = true;
                            enable_in(mods, &id);
                        },
                        cx,
                    );
                    window.close_dialog(cx);
                },
            );
            let body = div()
                .id("mods-ban-description")
                .child(text!(t("mods.ban_description")));

            dialog_shell(
                dialog.w(width),
                DialogTheme::Error,
                t("mods.ban_title"),
                body,
                dialog_buttons(accept, "mods-ban-cancel"),
                cx,
            )
        });
    }

    /// Refused while an install's `enabled` is unreadable, since the id couldn't leave it.
    fn confirm_remove(&mut self, loaded: &Mod, window: &mut Window, cx: &mut Context<'_, Self>) {
        let installs = &self.store.read(cx).settings().installs;
        let unreadable = installs
            .iter()
            .any(|install| matches!(install.mods, Lenient::Unknown(_)));
        if unreadable {
            self.show_error(t("mods.remove_blocked"), cx);
            return;
        }

        let page = cx.entity().downgrade();
        let (id, name) = (loaded.id.clone(), loaded.manifest.name.clone());
        let width = window.rem_size() * DIALOG_REM;
        window.open_dialog(cx, move |dialog, _, cx| {
            let (page, id) = (page.clone(), id.clone());
            let remove = PillButton::standard("mods-remove-confirm", t("mods.remove_confirm"))
                .on_click(move |_, window, cx| {
                    page.update(cx, |page, cx| page.remove(id.clone(), window, cx))
                        .ok();
                    window.close_dialog(cx);
                });
            let body = div()
                .id("mods-remove-description")
                .child(text!(t("mods.remove_description")));

            dialog_shell(
                dialog.w(width),
                DialogTheme::Error,
                tf("mods.remove_title", &[("name", &name)]),
                body,
                dialog_buttons(remove, "mods-remove-cancel"),
                cx,
            )
        });
    }

    /// Turns the mod off everywhere and deletes it only once that's saved.
    fn remove(&mut self, id: ModId, window: &mut Window, cx: &mut Context<'_, Self>) {
        let saved = self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    for install in installs {
                        if let Lenient::Known(mods) = &mut install.mods {
                            disable_in(mods, &id);
                        }
                    }
                },
                cx,
            );
            store.saved(cx)
        });

        let name = self
            .mods
            .iter()
            .find(|loaded| loaded.id == id)
            .map_or_else(|| id.to_string(), |loaded| loaded.manifest.name.clone());
        let library = self.library.clone();

        cx.spawn_in(window, async move |page, cx| {
            let removed = if saved.await {
                let removed = cx
                    .background_spawn(async move { library.remove(&id) })
                    .await;
                removed.map_err(|error| {
                    warn!("can't remove the mod {name}: {error}");
                    tf("mods.remove_failed", &[("name", &name)])
                })
            } else {
                Err(tf("mods.remove_unsaved", &[("name", &name)]))
            };

            page.update(cx, |page, cx| {
                if let Err(text) = removed {
                    page.show_error(text, cx);
                }

                page.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    fn open_add(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let target = target(
            self.install(cx)
                .and_then(|install| install.server_mode.known().copied()),
        );
        self.open_add_with(target, None, window, cx);
    }

    /// Opens Add Mod with a file from an Official launch already picked.
    pub(crate) fn save_file(
        &self,
        saving: Saving,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_add_with(Target::Official, Some(saving), window, cx);
    }

    fn open_add_with(
        &self,
        target: Target,
        saving: Option<Saving>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let installs = &self.store.read(cx).settings().installs;
        let taken = add_mod::Taken {
            game_dirs: installs
                .iter()
                .map(|install| install.folder.clone())
                .collect(),
            enabled: installs
                .iter()
                .filter_map(|install| install.mods.known())
                .flat_map(|mods| mods.enabled.iter().cloned())
                .collect(),
        };

        add_mod::open(
            cx.entity().downgrade(),
            self.library.clone(),
            target,
            taken,
            saving,
            window,
            cx,
        );
    }
}

fn disable_in(mods: &mut InstallMods, id: &ModId) {
    mods.enabled.retain(|enabled| enabled != id);
}

fn enable_in(mods: &mut InstallMods, id: &ModId) {
    disable_in(mods, id);
    mods.enabled.push(id.clone());
}

/// Changes the install's mods table, never one a newer version wrote.
fn change_mods(
    store: &Entity<SettingsStore>,
    install: &InstallId,
    change: impl FnOnce(&mut InstallMods),
    cx: &mut App,
) {
    store.update(cx, |store, cx| {
        store.update_installs(
            |installs| {
                let found = installs
                    .iter_mut()
                    .find(|candidate| candidate.id == *install);
                if let Some(Lenient::Known(mods)) = found.map(|install| &mut install.mods) {
                    change(mods);
                }
            },
            cx,
        );
    });
}

/// A risky action, then Cancel as the accent default.
fn dialog_buttons(action: PillButton, cancel_id: &'static str) -> Div {
    h_flex().gap(tokens::BUTTON_GAP).child(action).child(
        PillButton::accent(cancel_id, t("mods.cancel"))
            .compact()
            .on_click(|_, window, cx| window.close_dialog(cx)),
    )
}

impl Render for ModsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let page = div().id("mods-page").size_full().overflow_y_scroll();
        let Some(install) = self.install(cx).cloned() else {
            return page;
        };

        let target = target(install.server_mode.known().copied());
        let loaded = install.mods.known().map_or(&[][..], InstallMods::loaded);
        let any_enabled = self
            .mods
            .iter()
            .any(|shown| loads_on(shown, target) && loaded.contains(&shown.id));

        let sections = v_flex()
            .gap(tokens::SECTION_GAP + tokens::BUTTON_GAP)
            .child(page_title())
            .when(target == Target::Official && any_enabled, |el| {
                el.child(ban_warning())
            })
            .children(self.info_bars(&install, cx))
            .child(open_shen_section(
                &install,
                target,
                self.version,
                &self.manual_clients,
                &self.games,
                cx,
            ))
            .child(self.library_section(&install, target, cx));

        page.child(sections)
    }
}

impl ModsPage {
    /// An unreadable library or mods table, mods switched off, then the last notice.
    fn info_bars(&self, install: &Install, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        let mut bars = Vec::new();
        if self.list_failed {
            let bar = InfoBar::new(
                "mods-list-failed",
                t("mods.error_title"),
                t("mods.list_failed"),
            )
            .severity(Severity::Error);
            bars.push(bar.into_any_element());
        }

        if matches!(install.mods, Lenient::Unknown(_)) {
            let bar = InfoBar::new("mods-newer", t("mods.read_only"), t("mods.newer_version"));
            bars.push(bar.into_any_element());
        }

        if install
            .mods
            .known()
            .is_some_and(|mods| !mods.others_enabled)
        {
            let bar = InfoBar::new(
                "mods-others-off",
                t("mods.others_off_title"),
                t("mods.others_off"),
            )
            .wrap();
            bars.push(bar.into_any_element());
        }

        if let Some(notice) = &self.notice {
            let bar = InfoBar::new("mods-notice", notice.title.clone(), notice.message.clone())
                .severity(notice.severity)
                .on_close(
                    t("home.dismiss"),
                    cx.listener(|page, _, _, cx| {
                        page.notice = None;
                        cx.notify();
                    }),
                );
            bars.push(bar.into_any_element());
        }

        bars
    }

    /// Add Mod…, then the mods that load on `target` or are still enabled on this install.
    fn library_section(
        &self,
        install: &Install,
        target: Target,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mods = install.mods.known();
        let enabled = mods.map_or(&[][..], |mods| mods.enabled.as_slice());
        let listed: Vec<&Mod> = self
            .mods
            .iter()
            .filter(|loaded| loads_on(loaded, target) || enabled.contains(&loaded.id))
            .collect();
        let all_hidden =
            !self.mods.is_empty() && !listed.iter().any(|loaded| loads_on(loaded, target));
        let empty = self.listed && self.mods.is_empty() && !self.list_failed;

        let add = PillButton::standard("mods-add", t("mods.add"))
            .on_click(cx.listener(|page, _, window, cx| page.open_add(window, cx)));
        let rows: Vec<AnyElement> = listed
            .into_iter()
            .map(|loaded| self.render_mod(loaded, mods, target, cx))
            .collect();

        section("mods-library", t("mods.library"))
            .child(add)
            .when(empty, |el| el.child(render_empty(cx)))
            .when(all_hidden, |el| {
                el.child(note("mods-all-hidden", t("mods.all_hidden"), cx))
            })
            .when(!rows.is_empty(), |el| {
                el.child(
                    v_flex()
                        .id("mods-list")
                        .role(Role::List)
                        .aria_label(t("mods.library"))
                        .gap(tokens::SECTION_GAP)
                        .children(rows),
                )
            })
    }

    /// Muted when nothing in it loads on `target`, read only when `mods` is a newer version's.
    fn render_mod(
        &self,
        loaded: &Mod,
        mods: Option<&InstallMods>,
        target: Target,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let palette = tokens::palette(cx);
        let name = loaded.manifest.name.clone();
        let hidden = !loads_on(loaded, target);
        let on = mods.is_some_and(|mods| mods.enabled.contains(&loaded.id));
        let read_only = mods.is_none();
        let page = cx.entity().downgrade();

        let toggle_id = loaded.id.clone();
        let toggle_page = page.clone();
        let toggle = ToggleSwitch::new(
            SharedString::from(format!("mod-toggle-{}", loaded.id)),
            name.clone(),
            move |on, window, cx| {
                toggle_page
                    .update(cx, |page, cx| {
                        if on {
                            page.enable(toggle_id.clone(), window, cx);
                        } else {
                            page.disable(&toggle_id, cx);
                        }
                    })
                    .ok();
            },
        )
        .state_text(t(if on {
            "settings.enabled"
        } else {
            "settings.disabled"
        }))
        .when(on, ToggleSwitch::on)
        .when(read_only, ToggleSwitch::disabled);

        let removing = loaded.clone();
        let remove = PillButton::icon(
            SharedString::from(format!("mod-remove-{}", loaded.id)),
            Glyph::Delete,
            tf("mods.remove_tooltip", &[("name", &name)]),
        )
        .on_click(move |_, window, cx| {
            page.update(cx, |page, cx| page.confirm_remove(&removing, window, cx))
                .ok();
        })
        .when(read_only, PillButton::disabled);

        let refused = self
            .refused
            .as_ref()
            .filter(|(id, _)| *id == loaded.id)
            .map(|(_, reason)| {
                InfoBar::new(
                    SharedString::from(format!("mod-refused-{}", loaded.id)),
                    t("mods.error_title"),
                    reason.clone(),
                )
                .severity(Severity::Error)
            });

        v_flex()
            .id(SharedString::from(format!("mod-{}", loaded.id)))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .items_start()
            .gap(tokens::LABEL_GAP)
            .child(
                v_flex()
                    .gap(tokens::STATUS_GAP)
                    .child(
                        div()
                            .text_size(tokens::TEXT_BODY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(hidden, |el| el.text_color(palette.text_secondary))
                            .child(Text::new_inaccessible(name.into())),
                    )
                    .child(caption(kinds_text(loaded), cx)),
            )
            .child(h_flex().gap(tokens::CARD_PAD).child(toggle).child(remove))
            .when(hidden, |el| {
                el.child(note(
                    SharedString::from(format!("mod-hidden-{}", loaded.id)),
                    t("mods.hidden_enabled"),
                    cx,
                ))
            })
            .children(refused)
            .into_any_element()
    }
}

/// The ways the mod loads, as one caption.
fn kinds_text(loaded: &Mod) -> String {
    let manifest = &loaded.manifest;
    let proxy = manifest
        .proxy
        .as_ref()
        .map(|proxy| tf("mods.kind_proxy", &[("name", &proxy.name)]));
    let chainload = manifest
        .chainload
        .as_ref()
        .map(|_| t("mods.kind_chainload"));
    let companion = manifest
        .companion
        .as_ref()
        .map(|_| t("mods.kind_companion"));

    proxy
        .into_iter()
        .chain(chainload)
        .chain(companion)
        .collect::<Vec<_>>()
        .join(" · ")
}

fn ban_warning() -> InfoBar {
    InfoBar::new(
        "mods-ban-warning",
        t("mods.ban_risk"),
        t("mods.ban_warning"),
    )
    .severity(Severity::Warning)
}

fn page_title() -> impl IntoElement {
    div()
        .id("mods-title")
        .role(Role::Heading)
        .aria_level(1)
        .text_size(tokens::TEXT_TITLE_LARGE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(t("nav.mods"))
}

fn caption(body: String, cx: &App) -> impl IntoElement {
    div()
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(body))
}

/// A caption read out as a status, since it says why a row or the list looks as it does.
fn note(id: impl Into<SharedString>, body: String, cx: &App) -> impl IntoElement {
    div()
        .id(id.into())
        .role(Role::Status)
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(body))
}

/// A row's name over its caption, then its control, like a labelled setting.
fn builtin_row(
    id: &'static str,
    name: String,
    detail: String,
    control: Option<AnyElement>,
    cx: &App,
) -> AnyElement {
    v_flex()
        .id(id)
        .role(Role::Group)
        .aria_label(name.clone())
        .items_start()
        .gap(tokens::LABEL_GAP)
        .child(
            v_flex()
                .gap(tokens::STATUS_GAP)
                .child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Text::new_inaccessible(name.into())),
                )
                .child(note(SharedString::from(format!("{id}-state")), detail, cx)),
        )
        .children(control)
        .into_any_element()
}

/// The client patch, which the server mode decides, and the GM panel on a Global Open Shen install.
fn open_shen_section(
    install: &Install,
    target: Target,
    version: Option<Version>,
    manual_clients: &[Edition],
    games: &Entity<Games>,
    cx: &App,
) -> Div {
    let mode = install.server_mode.known().copied();
    let manual = mode
        .and_then(ServerMode::patch_edition)
        .is_some_and(|edition| manual_clients.contains(&edition));
    let patch = match mode {
        None => t("mods.patch_unknown"),
        Some(ServerMode::Official) => t("mods.patch_off"),
        Some(ServerMode::Offline | ServerMode::Hosted | ServerMode::LocalServer) => {
            let key = if manual {
                "mods.patch_on_manual"
            } else {
                "mods.patch_on"
            };
            tf(key, &[("mode", &server_mode_name(mode))])
        }
    };
    let kept = games.read(cx).gm_panel();
    let gm_panel = target == Target::OpenShen && gm::fits(install.region.known(), version, kept);

    section("mods-open-shen", t("nav.open_shen"))
        .child(builtin_row("mods-patch", t("mods.patch"), patch, None, cx))
        .when(gm_panel, |el| el.child(gm_row(install, games, cx)))
}

fn gm_row(install: &Install, games: &Entity<Games>, cx: &App) -> AnyElement {
    builtin_row(
        "mods-gm",
        t("mods.gm_panel"),
        gm_caption(
            games.read(cx).gm_download(),
            install,
            games.read(cx).gm_panel(),
        ),
        Some(gm_switch(
            "mods-gm-toggle",
            t("mods.gm_panel"),
            install,
            games,
        )),
        cx,
    )
}

pub(super) fn gm_switch(
    id: &'static str,
    label: String,
    install: &Install,
    games: &Entity<Games>,
) -> AnyElement {
    let (install_id, games) = (install.id.clone(), games.clone());

    ToggleSwitch::new(id, label, move |on, _, cx| {
        games.update(cx, |games, cx| {
            if on {
                games.enable_gm_overlay(&install_id, cx);
            } else {
                games.disable_gm_overlay(&install_id, cx);
            }
        });
    })
    .state_text(t(if install.gm_overlay {
        "settings.enabled"
    } else {
        "settings.disabled"
    }))
    .when(install.gm_overlay, ToggleSwitch::on)
    .into_any_element()
}

/// Picks the GM panel's caption, showing a failed download only under a switch that's on.
pub(super) fn gm_caption(download: GmDownload, install: &Install, panel: Panel) -> String {
    match download {
        GmDownload::Kept if panel == Panel::Manual => t("mods.gm_installed_manually"),
        GmDownload::Kept => t("mods.gm_installed"),
        GmDownload::Running(current, total) => tf(
            "mods.gm_downloading",
            &[("percent", &i18n::percent(percent(current, total)))],
        ),
        GmDownload::Failed if install.gm_overlay => t("mods.gm_failed"),
        GmDownload::Missing | GmDownload::Failed => t("mods.gm_not_installed"),
    }
}

/// The empty list's title and hint, faded.
fn render_empty(cx: &App) -> AnyElement {
    let palette = tokens::palette(cx);

    v_flex()
        .id("mods-empty")
        .role(Role::Status)
        .gap(tokens::STATUS_GAP)
        .text_color(palette.text_secondary)
        .child(
            div()
                .text_size(tokens::TEXT_BODY_LARGE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(text!(t("mods.empty_title"))),
        )
        .child(
            div()
                .text_size(tokens::TEXT_BODY)
                .child(text!(t("mods.empty_description"))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use compass_core::mods::{ChainloadDll, ModManifest, Preset};

    use super::*;

    fn library_mod(id: &str, manifest: ModManifest) -> Mod {
        Mod {
            id: ModId::try_from(id.to_owned()).expect("id"),
            dir: PathBuf::from("/data/mods").join(id),
            manifest,
        }
    }

    fn id(text: &str) -> ModId {
        ModId::try_from(text.to_owned()).expect("id")
    }

    #[test]
    fn official_and_unknown_modes_target_the_official_servers() {
        assert_eq!(
            target(Some(ServerMode::Official)),
            Target::Official,
            "official"
        );
        assert_eq!(target(None), Target::Official, "unknown");
        for mode in [
            ServerMode::Offline,
            ServerMode::Hosted,
            ServerMode::LocalServer,
        ] {
            assert_eq!(target(Some(mode)), Target::OpenShen, "{mode:?}");
        }
    }

    #[test]
    fn enabling_a_second_proxy_of_one_name_names_the_enabled_holder() {
        let other = ModManifest {
            name: "Other".to_owned(),
            ..Preset::ReShade.manifest("o.dll")
        };
        let library = [
            library_mod("a-other", other),
            library_mod("reshade", Preset::ReShade.manifest("ReShade64.dll")),
        ];

        let found = conflict(&library, &[id("reshade")], &id("a-other"));

        let expected = Conflict::Proxy {
            name: "dxgi.dll".to_owned(),
            holder: "ReShade".to_owned(),
        };
        assert_eq!(found, Some(expected));
    }

    #[test]
    fn a_disabled_proxy_of_the_same_name_is_no_conflict() {
        let library = [
            library_mod("first", Preset::ReShade.manifest("a.dll")),
            library_mod("second", Preset::ReShade.manifest("b.dll")),
        ];

        assert_eq!(conflict(&library, &[], &id("second")), None);
    }

    #[test]
    fn a_conflict_only_the_official_servers_would_meet_is_found() {
        let library = [
            library_mod("first", Preset::GiDlss.manifest("a.dll")),
            library_mod("second", Preset::GiDlss.manifest("b.dll")),
        ];

        let found = conflict(&library, &[id("first")], &id("second"));

        let expected = Conflict::Proxy {
            name: "Astrolabe.dll".to_owned(),
            holder: "gi-dlss".to_owned(),
        };
        assert_eq!(found, Some(expected));
    }

    #[test]
    fn enabling_a_second_wrapping_companion_names_the_enabled_holder() {
        let other = ModManifest {
            name: "Other unlocker".to_owned(),
            ..Preset::FpsUnlocker.manifest("other.exe")
        };
        let library = [
            library_mod("a-other", other),
            library_mod("unlocker", Preset::FpsUnlocker.manifest("unlocker.exe")),
            library_mod("xxmi", Preset::Xxmi.manifest("xxmi.exe")),
        ];

        let found = conflict(&library, &[id("unlocker"), id("xxmi")], &id("a-other"));

        let expected = Conflict::Wrapping { holder: "FPS unlocker".to_owned() };
        assert_eq!(found, Some(expected));
        assert_eq!(
            conflict(&library, &[id("unlocker")], &id("xxmi")),
            None,
            "a companion started before the game fits beside it"
        );
    }

    #[test]
    fn a_mod_that_doesnt_wrap_the_game_is_never_refused_for_a_wrapping_conflict() {
        let other = ModManifest {
            name: "Other unlocker".to_owned(),
            ..Preset::FpsUnlocker.manifest("other.exe")
        };
        let library = [
            library_mod("other", other),
            library_mod("reshade", Preset::ReShade.manifest("ReShade64.dll")),
            library_mod("unlocker", Preset::FpsUnlocker.manifest("unlocker.exe")),
        ];

        let found = conflict(&library, &[id("unlocker"), id("other")], &id("reshade"));

        assert_eq!(found, None);
    }

    #[test]
    fn a_chainload_only_mod_loads_only_in_open_shen() {
        let manifest = ModManifest {
            name: "Panel".to_owned(),
            proxy: None,
            chainload: Some(ChainloadDll { file: "panel.dll".to_owned() }),
            companion: None,
        };
        let panel = library_mod("panel", manifest);

        assert!(!loads_on(&panel, Target::Official), "official");
        assert!(loads_on(&panel, Target::OpenShen), "open shen");
        let reshade = library_mod("reshade", Preset::ReShade.manifest("ReShade64.dll"));
        assert!(
            loads_on(&reshade, Target::Official),
            "a proxy loads on official"
        );
    }
}
