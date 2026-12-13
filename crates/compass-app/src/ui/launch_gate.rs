//! What stands in front of a launch: the ban-risk notice, the Local server, a leftover patch.

use std::time::Duration;

use compass_core::game::needs_ban_risk_notice;
use compass_core::openshen::offline::OfflineError;
use compass_core::openshen::{ServerAddress, ServerMode};
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncApp, Entity, Window, div, text};

use super::add_mod::Saving;
use super::components::{DialogTheme, PillButton, dialog_shell};
use super::errors::leftover_text;
use super::mods::ModsPage;
use super::server::ServerPage;
use super::tokens;
use crate::games::{Games, LaunchError, Leftover};
use crate::i18n::t;
use crate::store::SettingsStore;

const DIALOG_REM: f32 = 32.;
const SERVER_READY_POLL: Duration = Duration::from_millis(250);

/// Plays `install`, asking first when an Official launch would carry mods.
pub(crate) fn play(
    install: Install,
    games: Entity<Games>,
    store: Entity<SettingsStore>,
    server: Entity<ServerPage>,
    window: &mut Window,
    cx: &mut App,
) {
    if !needs_ban_risk_notice(&install) {
        start(&install, &games, &server, cx);
        return;
    }

    if window.has_active_dialog(cx) {
        return;
    }

    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let (games, store, id) = (games.clone(), store.clone(), install.id.clone());
        let server = server.clone();
        let buttons = h_flex()
            .gap(tokens::BUTTON_GAP)
            .child(
                PillButton::standard("launch-gate-accept", t("launch_gate.accept")).on_click(
                    move |_, window, cx| {
                        window.close_dialog(cx);
                        accept_and_play(&id, &games, &store, &server, cx);
                    },
                ),
            )
            .child(
                PillButton::accent("launch-gate-cancel", t("launch_gate.cancel"))
                    .compact()
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );

        dialog_shell(
            dialog.w(width),
            DialogTheme::Error,
            t("mods.ban_title"),
            div().child(text!(t("mods.ban_description"))),
            buttons,
            cx,
        )
    });
}

fn accept_and_play(
    id: &InstallId,
    games: &Entity<Games>,
    store: &Entity<SettingsStore>,
    server: &Entity<ServerPage>,
    cx: &mut App,
) {
    store.update(cx, |store, cx| {
        store.update_installs(
            |installs| {
                let install = installs.iter_mut().find(|install| install.id == *id);
                if let Some(Lenient::Known(mods)) = install.map(|install| &mut install.mods) {
                    mods.ban_risk_accepted = true;
                }
            },
            cx,
        );
    });

    let settings = store.read(cx).settings();
    let Some(install) = settings
        .installs
        .iter()
        .find(|install| install.id == *id)
        .cloned()
    else {
        return;
    };

    start(&install, games, server, cx);
}

/// Plays, resolving a bare Hosted host or starting a Local Server that doesn't answer yet first.
///
/// One server runs at a time, so a launch while it serves another install, or none, is refused.
/// Offline's patch starts its own on the same ports, so it's refused while this one runs at all.
fn start(install: &Install, games: &Entity<Games>, server: &Entity<ServerPage>, cx: &mut App) {
    let bare_host = install
        .hosted_address
        .as_deref()
        .and_then(|saved| ServerAddress::parse(saved).ok())
        .filter(ServerAddress::is_bare_host);
    let hosted = install.server_mode == Lenient::Known(ServerMode::Hosted);
    if hosted && let Some(address) = bare_host {
        games.update(cx, |games, cx| {
            games.play_once_resolved(install, address, cx);
        });
        return;
    }

    let offline = install.server_mode == Lenient::Known(ServerMode::Offline);
    if offline && server.read(cx).busy() {
        let error = LaunchError::Offline(OfflineError::LocalServerRunning);
        games.update(cx, |_, cx| Games::refuse(install, error, cx));
        return;
    }

    let local = install.server_mode == Lenient::Known(ServerMode::LocalServer);
    let page = server.read(cx);
    let serving = page.serving().cloned();
    if local && page.busy() && serving.as_ref() != Some(&install.id) {
        games.update(cx, |games, cx| {
            games.refuse_server_in_use(install, serving.as_ref(), cx);
        });
        return;
    }
    if !local || server.read(cx).ready().is_some() {
        games.update(cx, |games, cx| games.play(install, cx));
        return;
    }

    if games.read(cx).busy_reason(&install.id).is_some() {
        return;
    }

    server.update(cx, |server, cx| server.start(Some(install.id.clone()), cx));
    let (server, id) = (server.clone(), install.id.clone());
    let ready = cx.spawn(async move |cx| {
        if server_ready(&server, &id, cx).await {
            Ok(())
        } else {
            Err(LaunchError::ServerNotReady)
        }
    });
    games.update(cx, |games, cx| games.play_when_ready(install, ready, cx));
}

/// Waits for the server's own verdict: ready, stopped, or silent past its `READY_TIMEOUT`.
async fn server_ready(server: &Entity<ServerPage>, id: &InstallId, cx: &mut AsyncApp) -> bool {
    loop {
        let (ready, failed) = server.read_with(cx, |server, _| {
            let ours = server.serving() == Some(id);
            (
                server
                    .ready()
                    .is_some_and(|(serving, _)| serving == Some(id)),
                !ours || server.gave_up(),
            )
        });
        if ready {
            return true;
        }
        if failed {
            return false;
        }

        cx.background_executor().timer(SERVER_READY_POLL).await;
    }
}

/// Offers to put back a patch file a launch found, or to discard a backup an update made stale.
///
/// Someone else's patch can also be saved as a mod, or launched once when no original sits by.
/// False when another dialog is open, so the caller can say it some other way.
pub(crate) fn offer_fix(
    id: InstallId,
    leftover: Leftover,
    games: Entity<Games>,
    mods: Entity<ModsPage>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if window.has_active_dialog(cx) {
        return false;
    }

    let (title, fix) = match leftover {
        Leftover::Patch | Leftover::Foreign { .. } => {
            (t("launch.leftover_title"), t("launch.restore_files"))
        }
        Leftover::StaleBackup => (t("launch.stale_title"), t("launch.discard_backup")),
    };

    // The question needs Save as Mod beside it, so a notification gets `leftover_text` instead.
    let body = match leftover {
        Leftover::Foreign { .. } => t("launch.foreign_patch"),
        _ => leftover_text(leftover),
    };

    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let save = matches!(leftover, Leftover::Foreign { .. }).then(|| {
            let (games, mods, id) = (games.clone(), mods.clone(), id.clone());
            PillButton::standard("leftover-save", t("launch.save_as_mod")).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    save_as_mod(&id, leftover, &games, &mods, window, cx);
                },
            )
        });

        let anyway = matches!(leftover, Leftover::Foreign { original: false }).then(|| {
            let (games, id) = (games.clone(), id.clone());
            PillButton::standard("leftover-anyway", t("launch.launch_anyway")).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    games.update(cx, |games, cx| games.launch_anyway(&id, cx));
                },
            )
        });

        let (games, id) = (games.clone(), id.clone());
        let buttons = h_flex()
            .gap(tokens::BUTTON_GAP)
            .children(save)
            .child(PillButton::standard("leftover-fix", fix.clone()).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    games.update(cx, |games, cx| games.fix_leftover(&id, leftover, cx));
                },
            ))
            .children(anyway)
            .child(
                PillButton::accent("leftover-cancel", t("home.cancel"))
                    .compact()
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );

        dialog_shell(
            dialog.w(width),
            DialogTheme::Error,
            title.clone(),
            div().child(text!(body.clone())),
            buttons,
            cx,
        )
    });

    true
}

/// Opens Add Mod on a copy of the refused `Astrolabe.dll`, restoring the files once it's added.
fn save_as_mod(
    id: &InstallId,
    leftover: Leftover,
    games: &Entity<Games>,
    mods: &Entity<ModsPage>,
    window: &Window,
    cx: &mut App,
) {
    let copied = games.read(cx).copy_foreign_patch(id, cx);
    let (games, mods, id) = (games.clone(), mods.clone(), id.clone());
    window
        .spawn(cx, async move |cx| {
            let Some(file) = copied.await else {
                let failed = Notification::error(t("mods.error_other"));
                cx.update(|window, cx| window.push_notification(failed, cx))
                    .ok();

                return;
            };

            let then = Box::new(move |cx: &mut App| {
                games.update(cx, |games, cx| games.fix_leftover(&id, leftover, cx));
            });

            cx.update(|window, cx| {
                mods.update(cx, |page, cx| {
                    page.save_file(Saving { file, then }, window, cx);
                });
            })
            .ok();
        })
        .detach();
}
