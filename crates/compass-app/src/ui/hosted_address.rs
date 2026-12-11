//! The Hosted server address box, its save and its error line.

use compass_core::openshen::{AddressError, ServerAddress};
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, Role, Subscription, Window, div, text};

use super::components::TextBox;
use super::tokens;
use crate::i18n::t;
use crate::store::SettingsStore;

pub(crate) struct AddressBox {
    id: InstallId,
    store: Entity<SettingsStore>,
    input: Entity<InputState>,
    header: String,
    /// Shown under the box while the address is valid.
    help: Option<String>,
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
        let subscriptions = vec![cx.subscribe(&input, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save(cx);
            }
        })];

        Self {
            id: install.id.clone(),
            store: store.clone(),
            input,
            header,
            help,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// Saves the address as the launch sends it, or shows why it can't be one.
    fn save(&mut self, cx: &mut Context<'_, Self>) {
        let typed = self.input.read(cx).value();
        let Ok(address) = hosted_address(&typed) else {
            self.error = Some(t("game_settings.hosted_invalid"));
            cx.notify();
            return;
        };

        self.error = None;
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

/// The Hosted address as the launch sends it, `host:port`; an empty field clears it.
fn hosted_address(typed: &str) -> Result<Option<String>, AddressError> {
    if typed.trim().is_empty() {
        return Ok(None);
    }

    ServerAddress::parse(typed).map(|address| Some(address.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hosted_address_is_saved_with_its_port_and_a_blank_one_clears_it() {
        assert_eq!(
            hosted_address(" play.example.org "),
            Ok(Some("play.example.org:8080".to_owned())),
            "port written out"
        );
        assert_eq!(hosted_address("  "), Ok(None), "blank");
        assert_eq!(
            hosted_address("http://play.example.org"),
            Err(AddressError::Scheme),
            "scheme"
        );
    }
}
