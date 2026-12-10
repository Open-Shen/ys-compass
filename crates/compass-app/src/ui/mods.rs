//! The Mods page: the client patch, the GM panel and the library's mods, each toggled per install.

use std::slice;

use compass_core::hyp::Region;
use compass_core::mods::{InstallMods, Mod, ModId, ModLibrary, ModsError, Target, plan};
use compass_core::openshen::ServerMode;
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, Role, SharedString, Subscription, Task, Window, div,
    text,
};
use tracing::warn;

use super::home::server_mode_name;
use super::{add_mod, theme};
use crate::i18n::{t, tf};
use crate::store::SettingsStore;

/// Two mods that would load under one proxy name.
#[derive(Debug, PartialEq, Eq)]
struct Conflict {
    name: String,
    holder: String,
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

/// Plans the enabled mods plus `candidate`, last so a holder is named, for both targets.
fn conflict(library: &[Mod], enabled: &[ModId], candidate: &ModId) -> Option<Conflict> {
    let mut would_be: Vec<Mod> = library
        .iter()
        .filter(|loaded| loaded.id != *candidate && enabled.contains(&loaded.id))
        .cloned()
        .collect();
    would_be.extend(
        library
            .iter()
            .find(|loaded| loaded.id == *candidate)
            .cloned(),
    );

    [Target::Official, Target::OpenShen]
        .into_iter()
        .find_map(|target| match plan(&would_be, target) {
            Err(ModsError::ProxyConflict { name, holder, .. }) => Some(Conflict { name, holder }),
            _ => None,
        })
}

/// Does anything in the mod load on `target`?
pub(super) fn loads_on(loaded: &Mod, target: Target) -> bool {
    plan(slice::from_ref(loaded), target).is_ok_and(|planned| planned.skipped.is_empty())
}

pub(crate) struct ModsPage {
    store: Entity<SettingsStore>,
    install: Option<InstallId>,
    library: ModLibrary,
    mods: Vec<Mod>,
    list_failed: bool,
    /// The mod a toggle left off, with the reason under its row.
    refused: Option<(ModId, String)>,
    listing: Option<Task<()>>,
    _store: Subscription,
}

impl ModsPage {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        install: Option<InstallId>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let library = ModLibrary::new(store.read(cx).data_dir());
        let observed = cx.observe(&store, |_, _, cx| cx.notify());
        let mut page = Self {
            store,
            install,
            library,
            mods: Vec::new(),
            list_failed: false,
            refused: None,
            listing: None,
            _store: observed,
        };

        page.refresh(cx);

        page
    }

    pub(crate) fn select_install(&mut self, install: Option<InstallId>) {
        self.install = install;
        self.refused = None;
    }

    /// Lists the library again, off the UI thread.
    pub(super) fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let library = self.library.clone();
        let listed = cx.background_spawn(async move { library.list() });
        self.listing = Some(cx.spawn(async move |page, cx| {
            let listed = listed.await;
            page.update(cx, |page, cx| {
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

    /// Leaves the mod off when its proxy name is taken, and asks first on an official install.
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
            let reason = tf(
                "mods.conflict",
                &[("holder", &conflict.holder), ("name", &conflict.name)],
            );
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
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (store, install, id) = (store.clone(), install.clone(), id.clone());
            alert
                .title(t("mods.ban_title"))
                .description(t("mods.ban_description"))
                .ok_text(t("mods.ban_confirm"))
                .cancel_text(t("mods.cancel"))
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    change_mods(
                        &store,
                        &install,
                        |mods| {
                            mods.ban_risk_accepted = true;
                            enable_in(mods, &id);
                        },
                        cx,
                    );
                    true
                })
        });
    }

    /// Refused while an install's `enabled` is unreadable, since the id couldn't leave it.
    fn confirm_remove(&self, loaded: &Mod, window: &mut Window, cx: &mut Context<'_, Self>) {
        let installs = &self.store.read(cx).settings().installs;
        let unreadable = installs
            .iter()
            .any(|install| matches!(install.mods, Lenient::Unknown(_)));
        if unreadable {
            window.push_notification(Notification::error(t("mods.remove_blocked")), cx);
            return;
        }

        let page = cx.entity().downgrade();
        let (id, name) = (loaded.id.clone(), loaded.manifest.name.clone());
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (page, id) = (page.clone(), id.clone());
            alert
                .title(tf("mods.remove_title", &[("name", &name)]))
                .description(t("mods.remove_description"))
                .ok_text(t("mods.remove_confirm"))
                .cancel_text(t("mods.cancel"))
                .show_cancel(true)
                .on_ok(move |_, window, cx| {
                    page.update(cx, |page, cx| page.remove(id.clone(), window, cx))
                        .ok();
                    true
                })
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
                    tf("mods.remove_failed", &[("name", &name), ("error", &error)])
                })
            } else {
                Err(tf("mods.remove_unsaved", &[("name", &name)]))
            };

            page.update_in(cx, |page, window, cx| {
                if let Err(text) = removed {
                    window.push_notification(Notification::error(text), cx);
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

impl Render for ModsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let page = v_flex()
            .id("mods-page")
            .size_full()
            .gap_4()
            .overflow_y_scroll();
        let Some(install) = self.install(cx).cloned() else {
            return page;
        };

        let target = target(install.server_mode.known().copied());
        let (enabled, read_only) = match &install.mods {
            Lenient::Known(mods) => (mods.enabled.as_slice(), false),
            Lenient::Unknown(_) => (&[][..], true),
        };

        let listed: Vec<(&Mod, bool)> = self
            .mods
            .iter()
            .map(|loaded| (loaded, loads_on(loaded, target)))
            .filter(|(loaded, loads)| *loads || enabled.contains(&loaded.id))
            .collect();
        let any_enabled = listed
            .iter()
            .any(|(loaded, loads)| *loads && enabled.contains(&loaded.id));
        let all_hidden = !self.mods.is_empty() && !listed.iter().any(|(_, loads)| *loads);

        let mut rows = vec![patch_row(&install, cx)];
        if target == Target::OpenShen && install.region.known() == Some(&Region::Global) {
            rows.push(gm_row(cx));
        }

        for (loaded, _) in &listed {
            rows.push(self.render_mod(loaded, install.mods.known(), target, cx));
        }

        let header = render_header().child(Self::add_button(cx));
        let empty = (self.mods.is_empty() && !self.list_failed).then(Self::render_empty);
        let theme = cx.theme();

        page.child(header)
            .when(read_only, |page| {
                page.child(
                    div()
                        .id("mods-newer")
                        .role(Role::Status)
                        .text_sm()
                        .child(text!(t("mods.newer_version"))),
                )
            })
            .when(target == Target::Official && any_enabled, |page| {
                page.child(
                    h_flex()
                        .id("mods-ban-warning")
                        .role(Role::Status)
                        .gap_2()
                        .text_sm()
                        .text_color(theme.warning)
                        .child(IconName::TriangleAlert)
                        .child(text!(t("mods.ban_warning"))),
                )
            })
            .when(self.list_failed, |page| {
                page.child(
                    div()
                        .id("mods-list-failed")
                        .role(Role::Alert)
                        .text_sm()
                        .text_color(theme.danger)
                        .child(text!(t("mods.list_failed"))),
                )
            })
            .child(
                v_flex()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        div()
                            .when(index > 0, |row| row.border_t_1().border_color(theme.border))
                            .child(row)
                    })),
            )
            .when(all_hidden, |page| {
                page.child(
                    div()
                        .id("mods-all-hidden")
                        .role(Role::Status)
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(text!(t("mods.all_hidden"))),
                )
            })
            .children(empty)
    }
}

/// The title row; the page adds Add mod… to it.
fn render_header() -> Div {
    let title = t("page.mods");

    h_flex().justify_between().items_center().child(
        div()
            .id("mods-title")
            .role(Role::Heading)
            .aria_level(1)
            .aria_label(title.clone())
            .text_xl()
            .font_family(theme::DISPLAY_FONT)
            .font_weight(FontWeight::BOLD)
            .child(title),
    )
}

impl ModsPage {
    fn add_button(cx: &mut Context<'_, Self>) -> Button {
        Button::new("mods-add")
            .icon(IconName::Plus)
            .label(t("mods.add"))
            .on_click(cx.listener(|page, _, window, cx| page.open_add(window, cx)))
    }

    fn render_empty() -> AnyElement {
        div()
            .id("mods-empty")
            .role(Role::Status)
            .child(
                Empty::new().header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child(text!(t("mods.empty_title"))))
                        .description(
                            EmptyDescription::new().child(text!(t("mods.empty_description"))),
                        ),
                ),
            )
            .into_any_element()
    }

    /// Muted when nothing in it loads on `target`, read only when `mods` is a newer version's.
    fn render_mod(
        &self,
        loaded: &Mod,
        mods: Option<&InstallMods>,
        target: Target,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let name = loaded.manifest.name.clone();
        let hidden = !loads_on(loaded, target);
        let refused = self
            .refused
            .as_ref()
            .filter(|(id, _)| *id == loaded.id)
            .map(|(_, reason)| reason.clone());

        let toggle_id = loaded.id.clone();
        let toggle = Switch::new(SharedString::from(format!("mod-toggle-{}", loaded.id)))
            .checked(mods.is_some_and(|mods| mods.enabled.contains(&loaded.id)))
            .disabled(mods.is_none())
            .accessibility_label(name.clone())
            .on_click(cx.listener(move |page, on: &bool, window, cx| {
                if *on {
                    page.enable(toggle_id.clone(), window, cx);
                } else {
                    page.disable(&toggle_id, cx);
                }
            }));

        let removing = loaded.clone();
        let remove_label = tf("mods.remove_tooltip", &[("name", &name)]);
        let remove = Button::new(SharedString::from(format!("mod-remove-{}", loaded.id)))
            .ghost()
            .small()
            .icon(IconName::Delete)
            .disabled(mods.is_none())
            .accessibility_label(remove_label.clone())
            .tooltip(remove_label)
            .on_click(cx.listener(move |page, _, window, cx| {
                page.confirm_remove(&removing, window, cx);
            }));

        let (danger, muted) = (cx.theme().danger, cx.theme().muted_foreground);
        let detail = h_flex()
            .gap_1()
            .flex_wrap()
            .children(kind_tags(loaded))
            .when(hidden, |detail| {
                detail.child(
                    div()
                        .id(SharedString::from(format!("mod-hidden-{}", loaded.id)))
                        .text_xs()
                        .child(text!(t("mods.hidden_enabled"))),
                )
            })
            .when_some(refused, |detail, reason| {
                detail.child(
                    div()
                        .id(SharedString::from(format!("mod-refused-{}", loaded.id)))
                        .role(Role::Alert)
                        .text_xs()
                        .text_color(danger)
                        .child(text!(reason)),
                )
            });

        let row = mod_row(
            name,
            detail.into_any_element(),
            h_flex().gap_2().child(toggle).child(remove),
        );

        div()
            .when(hidden, |row| row.text_color(muted))
            .child(row)
            .into_any_element()
    }
}

fn kind_tags(loaded: &Mod) -> Vec<Tag> {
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
        .map(|label| Tag::secondary().small().child(label))
        .collect()
}

/// A row: the name over its detail, the controls at the end.
fn mod_row(name: String, detail: AnyElement, controls: impl IntoElement) -> AnyElement {
    h_flex()
        .justify_between()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .child(
            v_flex()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(text!(name)),
                )
                .child(detail),
        )
        .child(controls)
        .into_any_element()
}

fn caption(id: &'static str, body: String, cx: &App) -> AnyElement {
    div()
        .id(id)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text!(body))
        .into_any_element()
}

/// The client patch isn't a toggle: the server mode decides it.
fn patch_row(install: &Install, cx: &App) -> AnyElement {
    let mode = install.server_mode.known().copied();
    let body = match mode {
        None => t("mods.patch_unknown"),
        Some(ServerMode::Official) => t("mods.patch_off"),
        Some(ServerMode::Offline | ServerMode::Hosted | ServerMode::LocalServer) => {
            tf("mods.patch_on", &[("mode", &server_mode_name(mode))])
        }
    };

    mod_row(
        t("mods.patch"),
        caption("mods-patch-state", body, cx),
        div(),
    )
}

/// Disabled until autopatch serves `gm_overlay.dll`.
fn gm_row(cx: &App) -> AnyElement {
    let toggle = Switch::new("mods-gm-toggle")
        .checked(false)
        .disabled(true)
        .accessibility_label(t("mods.gm_panel"));

    mod_row(
        t("mods.gm_panel"),
        caption("mods-gm-state", t("mods.gm_unavailable"), cx),
        toggle,
    )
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

        let expected = Conflict {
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

        let expected = Conflict {
            name: "Astrolabe.dll".to_owned(),
            holder: "gi-dlss".to_owned(),
        };
        assert_eq!(found, Some(expected));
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
