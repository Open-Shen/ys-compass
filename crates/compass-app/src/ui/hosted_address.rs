//! The Hosted server address box, its save, its error line and whether the server answers.

use compass_core::openshen::{AddressError, ServerAddress, ServerMode, hosted};
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Role, Subscription, Task, Window, div, text};

use super::components::TextBox;
use super::errors::hosted_unreachable_text;
use super::tokens;
use crate::i18n::{t, tf};
use crate::runtime;
use crate::store::SettingsStore;

pub(crate) enum AddressLayout {
    /// Game Settings: the help line, and whether the server answers.
    Page { help: String },
    /// Quick Settings: the box and its error line only.
    Compact,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Reachability {
    Checking,
    Online,
    /// The address as saved, so a bare host's line names the origins tried.
    Offline(ServerAddress),
}

pub(crate) struct AddressBox {
    id: InstallId,
    store: Entity<SettingsStore>,
    input: Entity<InputState>,
    header: String,
    layout: AddressLayout,
    /// The saved address this box last saw, so a save from the other box refills it.
    saved: Option<String>,
    error: Option<String>,
    reachability: Option<Reachability>,
    /// The saved address whose answer is shown or on its way.
    checked: Option<String>,
    /// Dropping it aborts the probe, so an older answer never lands after a newer save.
    probe: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl AddressBox {
    pub(crate) fn new(
        install: &Install,
        store: &Entity<SettingsStore>,
        header: String,
        layout: AddressLayout,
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
                // Enter asks again even when the address is unchanged; clicking away doesn't.
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.checked = None;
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
            layout,
            saved: install.hosted_address.clone(),
            error,
            reachability: None,
            checked: None,
            probe: None,
            _subscriptions: subscriptions,
        }
    }

    /// Saves the address as the patch reads it, or shows why it can't be one.
    fn save(&mut self, cx: &mut Context<'_, Self>) {
        let typed = self.input.read(cx).value();
        let address = match hosted_address(&typed) {
            Ok(address) => address,
            Err(error) => {
                self.error = Some(error_text(&error));
                self.forget();
                cx.notify();
                return;
            }
        };

        self.error = None;
        self.saved.clone_from(&address);
        self.check(cx);
        self.store_address(address, cx);
    }

    fn store_address(&self, address: Option<String>, cx: &mut Context<'_, Self>) {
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
        let (stored, hosted) = self.install(cx).map_or((None, false), |install| {
            (install.hosted_address.clone(), is_hosted(install))
        });
        if stored != self.saved {
            let shown = stored.clone().unwrap_or_default();
            self.input
                .update(cx, |input, cx| input.set_value(shown, window, cx));
            self.saved = stored;
            self.error = None;
        }

        // A save elsewhere or a mode change only forgets; the page asks again when it shows.
        if !hosted || self.checked != self.saved {
            self.forget();
        }
        cx.notify();
    }

    /// Asks the saved address for its `server.json` in Hosted mode, unless its answer is known.
    pub(crate) fn check(&mut self, cx: &mut Context<'_, Self>) {
        let Some(address) = self.address_to_probe(cx) else {
            self.forget();
            cx.notify();
            return;
        };
        if self.checked == self.saved {
            return;
        }

        self.checked.clone_from(&self.saved);
        self.reachability = Some(Reachability::Checking);
        let resolve = runtime::spawn(cx, hosted::resolve(address.clone()));
        self.probe = Some(cx.spawn(async move |this, cx| {
            // A probe that panicked reads as offline.
            let found = resolve.await.ok().flatten().map(|found| found.origin);
            this.update(cx, |this, cx| this.answered(address, found, cx))
                .ok();
        }));

        cx.notify();
    }

    fn address_to_probe(&self, cx: &App) -> Option<ServerAddress> {
        let page = matches!(self.layout, AddressLayout::Page { .. });
        if !page || !self.install(cx).is_some_and(is_hosted) {
            return None;
        }

        ServerAddress::parse(self.saved.as_deref()?).ok()
    }

    /// Shows the probe's answer, saving the origin a bare host resolved to.
    fn answered(
        &mut self,
        saved: ServerAddress,
        found: Option<ServerAddress>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(origin) = found else {
            self.reachability = Some(Reachability::Offline(saved));
            cx.notify();
            return;
        };

        self.reachability = Some(Reachability::Online);
        cx.notify();
        if saved.is_bare_host() {
            let origin = origin.to_string();
            self.checked = Some(origin.clone());
            self.store_address(Some(origin), cx);
        }
    }

    fn forget(&mut self) {
        self.probe = None;
        self.reachability = None;
        self.checked = None;
    }

    fn install<'a>(&self, cx: &'a App) -> Option<&'a Install> {
        self.store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|install| install.id == self.id)
    }
}

impl Render for AddressBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let help = match &self.layout {
            AddressLayout::Page { help } => Some(help.clone()),
            AddressLayout::Compact => None,
        };
        let note = match (self.error.clone(), help) {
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

        let status = self.reachability.as_ref().map(|reachability| {
            let (status, colour) = match reachability {
                Reachability::Checking => {
                    (t("game_settings.hosted_checking"), palette.text_secondary)
                }
                Reachability::Online => (t("game_settings.hosted_online"), palette.success),
                Reachability::Offline(saved) => (hosted_unreachable_text(saved), palette.critical),
            };

            LiveRegion::new("game-hosted-status", status)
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

fn is_hosted(install: &Install) -> bool {
    install.server_mode == Lenient::Known(ServerMode::Hosted)
}

/// Formats the typed address as it's saved.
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
    fn the_hosted_address_is_saved_as_the_patch_reads_it_and_a_blank_one_clears_it() {
        assert_eq!(
            hosted_address(" play.example.org "),
            Ok(Some("play.example.org".to_owned())),
            "bare host"
        );
        assert_eq!(
            hosted_address(" play.example.org:8080 "),
            Ok(Some("play.example.org:8080".to_owned())),
            "typed port"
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
