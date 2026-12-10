//! The body of the Remove install dialog: what goes, what stays, and the opt-in to delete.

use std::path::{Path, PathBuf};

use compass_core::game::{self, GameError};
use compass_core::jobs::JobError;
use compass_core::settings::Install;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Entity, Role, Window, div, text};

use crate::games::{Games, Removal};
use crate::i18n::{t, tf};
use crate::ui::play::job_error_text;

/// Entries named in the dialog before the rest are counted.
const KEPT_SHOWN: usize = 6;

/// What deleting would do to the folder, read off the UI thread when the dialog opens.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scan {
    canonical: PathBuf,
    kept: Vec<String>,
    refusal: Option<String>,
}

pub(crate) struct RemoveInstall {
    install: Install,
    games: Entity<Games>,
    removal: Removal,
    scan: Option<Scan>,
    error: Option<String>,
}

impl RemoveInstall {
    pub(crate) fn new(install: Install, games: Entity<Games>, cx: &mut Context<'_, Self>) -> Self {
        let folder = install.folder.clone();
        let scanned = cx.background_spawn(async move { scan(&folder) });
        cx.spawn(async move |this, cx| {
            let scanned = scanned.await;
            this.update(cx, |this, cx| {
                this.scan = Some(scanned);
                cx.notify();
            })
            .ok();
        })
        .detach();

        Self {
            install,
            games,
            removal: Removal::ListOnly,
            scan: None,
            error: None,
        }
    }

    /// Removes the install and closes the dialog, or says why it can't and stays open.
    pub(crate) fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let refusal = match (&self.removal, &self.scan) {
            (Removal::ListOnly, _) => None,
            (Removal::DeleteFolder, None) => Some(t("remove.checking")),
            (Removal::DeleteFolder, Some(scan)) => scan.refusal.clone(),
        };
        let reason = refusal.or_else(|| self.games.read(cx).busy_reason(&self.install.id));
        if let Some(reason) = reason {
            self.error = Some(reason);
            cx.notify();
            return;
        }

        let (install, removal) = (self.install.clone(), self.removal);
        self.games
            .update(cx, |games, cx| games.remove(&install, removal, cx));
        window.close_dialog(cx);
    }

    fn delete_warning(&self, cx: &Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(scan) = &self.scan else {
            return div()
                .text_color(theme.muted_foreground)
                .child(text!(t("remove.checking")))
                .into_any_element();
        };

        let folder = scan.canonical.display().to_string();
        let mut warning = v_flex()
            .id("remove-warning")
            .role(Role::Alert)
            .gap_2()
            .text_color(theme.danger)
            .child(text!(tf("remove.delete_warning", &[("folder", &folder)])));

        if let Some(refusal) = &scan.refusal {
            warning = warning.child(text!(refusal.clone()));
        } else if !scan.kept.is_empty() {
            warning = warning.child(text!(kept_text(&scan.kept)));
        }

        warning.into_any_element()
    }
}

/// Names what stays, the first few by name and the rest as a count.
fn kept_text(kept: &[String]) -> String {
    let names = kept.iter().take(KEPT_SHOWN).cloned().collect::<Vec<_>>();
    let names = names.join(", ");
    match kept.len().saturating_sub(KEPT_SHOWN) {
        0 => tf("remove.kept", &[("names", &names)]),
        more => tf("remove.kept_more", &[("names", &names), ("count", &more)]),
    }
}

fn scan(folder: &Path) -> Scan {
    let canonical = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    let refuse = |error: GameError| Scan {
        canonical: canonical.clone(),
        kept: Vec::new(),
        refusal: Some(job_error_text(&JobError::Game(error))),
    };

    if let Err(error) = game::refuse_linked_folder(folder) {
        return refuse(error);
    }

    let entries = game::Install::open(folder).and_then(|install| {
        install.check()?;
        game::split_entries(install.folder(), install.region())
    });
    match entries {
        Ok(entries) => {
            let mut kept: Vec<_> = entries
                .other
                .iter()
                .filter_map(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            kept.sort();

            Scan { canonical, kept, refusal: None }
        }
        Err(error) => refuse(error),
    }
}

impl Render for RemoveInstall {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let deleting = self.removal == Removal::DeleteFolder;
        let body = if deleting {
            self.delete_warning(cx)
        } else {
            let folder = self.install.folder.display().to_string();
            div()
                .id("remove-description")
                .child(text!(tf("remove.description", &[("folder", &folder)])))
                .into_any_element()
        };

        v_flex()
            .gap_3()
            .child(div().text_sm().child(body))
            .child(
                Checkbox::new("remove-delete-folder")
                    .label(t("remove.delete_folder"))
                    .checked(deleting)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.removal = if *checked {
                            Removal::DeleteFolder
                        } else {
                            Removal::ListOnly
                        };
                        this.error = None;
                        cx.notify();
                    })),
            )
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .id("remove-error")
                        .role(Role::Alert)
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(text!(error)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_names_a_few_kept_entries_and_counts_the_rest() {
        let few = ["notes.txt".to_owned(), "OtherGame".to_owned()];
        assert_eq!(
            kept_text(&few),
            "These aren't part of the game and stay: notes.txt, OtherGame",
            "few"
        );

        let many: Vec<_> = (1..=8).map(|n| format!("f{n}")).collect();
        assert_eq!(
            kept_text(&many),
            "These aren't part of the game and stay: f1, f2, f3, f4, f5, f6 and 2 more",
            "many"
        );
    }
}
