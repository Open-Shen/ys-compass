//! Collapse's Error dialog in front of an Official launch with mods, asked once per install.

use compass_core::game::needs_ban_risk_notice;
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::{WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Window, div, text};

use super::components::{DialogTheme, PillButton, dialog_shell};
use super::tokens;
use crate::games::Games;
use crate::i18n::t;
use crate::store::SettingsStore;

const DIALOG_REM: f32 = 32.;

/// Plays `install`, asking first when an Official launch would carry mods.
pub(crate) fn play(
    install: Install,
    games: Entity<Games>,
    store: Entity<SettingsStore>,
    window: &mut Window,
    cx: &mut App,
) {
    if !needs_ban_risk_notice(&install) {
        games.update(cx, |games, cx| games.play(&install, cx));
        return;
    }

    if window.has_active_dialog(cx) {
        return;
    }

    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let (games, store, id) = (games.clone(), store.clone(), install.id.clone());
        let buttons = h_flex()
            .gap(tokens::BUTTON_GAP)
            .child(
                PillButton::standard("launch-gate-accept", t("launch_gate.accept")).on_click(
                    move |_, window, cx| {
                        window.close_dialog(cx);
                        accept_and_play(&id, &games, &store, cx);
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

    games.update(cx, |games, cx| games.play(&install, cx));
}
