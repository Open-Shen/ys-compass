//! The Hosted server address box, its save, its error line and whether the server answers.

use compass_core::openshen::{AddressError, ServerAddress, hosted};
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, Role, Subscription, Task, Window, div, text};

use super::components::TextBox;
use super::tokens;
use crate::i18n::{t, tf};
use crate::runtime;
use crate::store::SettingsStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reachability {
    Checking,
    Online,
    Offline,
}

pub(crate) struct AddressBox {
    id: InstallId,
    store: Entity<SettingsStore>,
    input: Entity<InputState>,
    header: String,
    /// Shown under the box while the address is valid.
    help: Option<String>,
    /// The saved address this box last saw, so a save from the other box refills it.
    saved: Option<String>,
    error: Option<String>,
    /// When set, each saved address is probed.
    http: Option<reqwest::Client>,
    reachability: Option<Reachability>,
    /// Dropping it aborts the probe, so an older answer never lands after a newer save.
    probe: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl AddressBox {
    pub(crate) fn new(
        install: &Install,
        store: &Entity<SettingsStore>,
        header: String,
        help: Option<String>,
        http: Option<reqwest::Client>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("game_settings.hosted_placeholder"))
                .default_value(install.hosted_address.clone().unwrap_or_default())
        });
        let subscriptions = vec![
            cx.subscribe(&input, |this, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save(cx);
                }
            }),
            cx.observe_in(store, window, |this, _, window, cx| this.refill(window, cx)),
        ];

        let error = install
            .hosted_address
            .as_deref()
            .and_then(|saved| ServerAddress::parse(saved).err())
            .map(|error| error_text(&error));

        Self {
            id: install.id.clone(),
            store: store.clone(),
            input,
            header,
            help,
            saved: install.hosted_address.clone(),
            error,
            http,
            reachability: None,
            probe: None,
            _subscriptions: subscriptions,
        }
    }

    /// Saves the address as the launch sends it, or shows why it can't be one.
    fn save(&mut self, cx: &mut Context<'_, Self>) {
        let typed = self.input.read(cx).value();
        let address = match hosted_address(&typed) {
            Ok(address) => address,
            Err(error) => {
                self.error = Some(error_text(&error));
                self.reachability = None;
                self.probe = None;
                cx.notify();
                return;
            }
        };

        self.error = None;
        self.saved.clone_from(&address);
        self.check(cx);
        cx.notify();
        let id = self.id.clone();
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(install) = installs.iter_mut().find(|install| install.id == id) {
                        install.hosted_address = address;
                    }
                },
                cx,
            );
        });
    }

    /// Shows the address another box saved.
    fn refill(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let stored = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|install| install.id == self.id)
            .and_then(|install| install.hosted_address.clone());
        if stored == self.saved {
            return;
        }

        let shown = stored.clone().unwrap_or_default();
        self.input
            .update(cx, |input, cx| input.set_value(shown, window, cx));
        self.saved = stored;
        self.error = None;
        self.check(cx);
        cx.notify();
    }

    /// Asks the saved address for its `server.json`, replacing any probe still running.
    pub(crate) fn check(&mut self, cx: &mut Context<'_, Self>) {
        self.probe = None;
        self.reachability = None;
        let address = self
            .saved
            .as_deref()
            .and_then(|saved| ServerAddress::parse(saved).ok());
        let (Some(_), Some(address)) = (&self.http, address) else {
            return;
        };

        self.reachability = Some(Reachability::Checking);
        let probe = runtime::spawn(cx, hosted::is_online(address));
        self.probe = Some(cx.spawn(async move |this, cx| {
            // A probe that panicked reads as offline.
            let online = probe.await.unwrap_or_default();

            this.update(cx, |this, cx| {
                this.reachability = Some(if online {
                    Reachability::Online
                } else {
                    Reachability::Offline
                });
                cx.notify();
            })
            .ok();
        }));
    }
}

impl Render for AddressBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let note = match (self.error.clone(), self.help.clone()) {
            (Some(error), _) => Some(
                div()
                    .id("game-hosted-error")
                    .role(Role::Alert)
                    .text_color(palette.critical)
                    .child(text!(error))
                    .into_any_element(),
            ),
            (None, Some(help)) => Some(
                div()
                    .text_color(palette.text_secondary)
                    .child(text!(help))
                    .into_any_element(),
            ),
            (None, None) => None,
        };

        let status = self.reachability.map(|reachability| {
            let (key, colour) = match reachability {
                Reachability::Checking => ("game_settings.hosted_checking", palette.text_secondary),
                Reachability::Online => ("game_settings.hosted_online", palette.success),
                Reachability::Offline => ("game_settings.hosted_offline", palette.critical),
            };

            LiveRegion::new("game-hosted-status", t(key))
                .text_size(tokens::TEXT_CAPTION)
                .text_color(colour)
        });

        let page = cx.entity().downgrade();
        let address = TextBox::new(&self.input, self.header.clone()).on_commit(move |_, cx| {
            page.update(cx, Self::save).ok();
        });

        v_flex()
            .w_full()
            .gap(tokens::BUTTON_GAP)
            .child(address)
            .children(status)
            .children(note.map(|note| div().text_size(tokens::TEXT_CAPTION).child(note)))
    }
}

/// Formats the typed address as the launch sends it.
///
/// An empty field clears it.
fn hosted_address(typed: &str) -> Result<Option<String>, AddressError> {
    if typed.trim().is_empty() {
        return Ok(None);
    }

    ServerAddress::parse(typed).map(|address| Some(address.to_string()))
}

fn error_text(error: &AddressError) -> String {
    match error {
        AddressError::BareHttpsPort(url) => tf("game_settings.hosted_https_port", &[("url", url)]),
        _ => t("game_settings.hosted_invalid"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_port_443_names_its_https_url_and_other_errors_the_address_forms() {
        let url = "https://play.example.net";
        let https = error_text(&AddressError::BareHttpsPort(url.to_owned()));

        assert!(https.contains(url), "{https}");
        assert_eq!(
            error_text(&AddressError::Fragment),
            t("game_settings.hosted_invalid")
        );
    }

    #[test]
    fn the_hosted_address_is_saved_as_the_launch_sends_it_and_a_blank_one_clears_it() {
        assert_eq!(
            hosted_address(" play.example.org "),
            Ok(Some("play.example.org:8080".to_owned())),
            "port written out"
        );
        assert_eq!(
            hosted_address("HTTPS://play.example.org:443/"),
            Ok(Some("https://play.example.org/".to_owned())),
            "URL"
        );
        assert_eq!(hosted_address("  "), Ok(None), "blank");
        assert_eq!(
            hosted_address("ftp://play.example.org"),
            Err(AddressError::UnsupportedScheme("ftp".to_owned())),
            "scheme"
        );
    }
}
