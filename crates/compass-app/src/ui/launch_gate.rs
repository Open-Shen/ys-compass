//! What stands in front of a launch: the ban-risk notice, the Local server, a leftover patch.

use std::time::{Duration, Instant};

use compass_core::game::needs_ban_risk_notice;
use compass_core::openshen::ServerMode;
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::{WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncApp, Entity, Window, div, text};

use super::components::{DialogTheme, PillButton, dialog_shell};
use super::errors::leftover_text;
use super::server::ServerPage;
use super::tokens;
use crate::games::{Games, Leftover};
use crate::i18n::t;
use crate::store::SettingsStore;

const DIALOG_REM: f32 = 32.;
/// How long a Local server launch waits for the server it started to answer `/healthz`.
const SERVER_READY_WAIT: Duration = Duration::from_secs(120);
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

/// Plays, starting the Local server first when the install needs it and it doesn't answer yet.
fn start(install: &Install, games: &Entity<Games>, server: &Entity<ServerPage>, cx: &mut App) {
    let local = install.server_mode == Lenient::Known(ServerMode::LocalServer);
    if !local || server.read(cx).ready().is_some() {
        games.update(cx, |games, cx| games.play(install, cx));
        return;
    }

    if games.read(cx).busy_reason(&install.id).is_some() {
        return;
    }

    server.update(cx, |server, cx| server.start(Some(install.id.clone()), cx));
    let server = server.clone();
    let ready = cx.spawn(async move |cx| server_ready(&server, cx).await);
    games.update(cx, |games, cx| games.play_when_ready(install, ready, cx));
}

/// Waits for the started server to answer, false once it stops or `SERVER_READY_WAIT` passes.
async fn server_ready(server: &Entity<ServerPage>, cx: &mut AsyncApp) -> bool {
    let deadline = Instant::now() + SERVER_READY_WAIT;
    while Instant::now() < deadline {
        let (ready, busy) =
            server.read_with(cx, |server, _| (server.ready().is_some(), server.busy()));
        if ready {
            return true;
        }
        if !busy {
            return false;
        }

        cx.background_executor().timer(SERVER_READY_POLL).await;
    }

    false
}

/// Offers to put back a patch file a launch found, or to discard a backup an update made stale.
///
/// False when another dialog is open, so the caller can say it some other way.
pub(crate) fn offer_fix(
    id: InstallId,
    leftover: Leftover,
    games: Entity<Games>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if window.has_active_dialog(cx) {
        return false;
    }

    let fix = match leftover {
        Leftover::Patch => t("launch.restore_files"),
        Leftover::StaleBackup => t("launch.discard_backup"),
    };
    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let (games, id) = (games.clone(), id.clone());
        let buttons = h_flex()
            .gap(tokens::BUTTON_GAP)
            .child(PillButton::standard("leftover-fix", fix.clone()).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    games.update(cx, |games, cx| games.fix_leftover(&id, leftover, cx));
                },
            ))
            .child(
                PillButton::accent("leftover-cancel", t("home.cancel"))
                    .compact()
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );

        dialog_shell(
            dialog.w(width),
            DialogTheme::Error,
            t("launch.leftover_title"),
            div().child(text!(leftover_text(leftover))),
            buttons,
            cx,
        )
    });

    true
}
