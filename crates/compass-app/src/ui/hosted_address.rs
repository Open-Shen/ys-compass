//! The Hosted server address box, its save and its error line.

use compass_core::openshen::{AddressError, ServerAddress};
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, Role, Subscription, Window, div, text};

use super::components::TextBox;
use super::tokens;
use crate::i18n::{t, tf};
use crate::store::SettingsStore;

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
    _subscriptions: Vec<Subscription>,
}

impl AddressBox {
    pub(crate) fn new(
        install: &Install,
        store: &Entity<SettingsStore>,
        header: String,
        help: Option<String>,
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
                cx.notify();
                return;
            }
        };

        self.error = None;
        self.saved.clone_from(&address);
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
        cx.notify();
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

        let page = cx.entity().downgrade();
        let address = TextBox::new(&self.input, self.header.clone()).on_commit(move |_, cx| {
            page.update(cx, Self::save).ok();
        });

        v_flex()
            .w_full()
            .gap(tokens::BUTTON_GAP)
            .child(address)
            .children(note.map(|note| div().text_size(tokens::TEXT_CAPTION).child(note)))
    }
}

/// The Hosted address as the launch sends it, a URL or `host:port`; an empty field clears it.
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
