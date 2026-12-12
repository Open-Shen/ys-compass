//! Collapse's uninstall dialog: what goes, what stays, and the opt-in to delete the files.

use std::path::{Path, PathBuf};

use compass_core::game::{self, FollowedLink, GameError, LinkedFiles, OtherInstalls, Shown};
use compass_core::settings::Install;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, Task, Window, div, text};

use super::components::{DialogTheme, PillButton, dialog_shell};
use super::errors::game_error_text;
use super::tokens;
use crate::games::{Games, PrefixRemoval, Removal, prefixes_dir};
use crate::i18n::{t, tf, tp};

/// Entries named in the dialog before the rest are counted.
const KEPT_SHOWN: usize = 6;
const DIALOG_REM: f32 = 32.;

/// What deleting would do to the folder, read off the UI thread when the dialog opens.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scan {
    canonical: PathBuf,
    kept: Vec<String>,
    refusal: Option<String>,
    /// Is the listed folder itself a link?
    folder_linked: bool,
    /// Why keeping the linked files is refused: a folder above this one is a link.
    parent_linked: Option<String>,
    /// The links a delete of the linked files goes through, or why it's refused.
    linked: Result<Vec<FollowedLink>, String>,
    /// The install's Wine prefix, when it exists inside Compass's data folder.
    prefix: Option<PathBuf>,
}

struct RemoveInstall {
    install: Install,
    games: Entity<Games>,
    removal: Removal,
    prefix_removal: PrefixRemoval,
    scan: Option<Scan>,
    error: Option<String>,
    /// The scan Uninstall runs again before deleting the linked files.
    rescan: Option<Task<()>>,
}

impl RemoveInstall {
    fn new(install: Install, games: Entity<Games>, cx: &mut Context<'_, Self>) -> Self {
        let folder = install.folder.clone();
        let prefix = own_prefix(&install, games.read(cx).data_dir(cx));
        let others = games.read(cx).other_folders(&install.id, cx);
        let scanned = cx.background_spawn(async move {
            let prefix = prefix.filter(|prefix| prefix.is_dir());
            Scan { prefix, ..scan(&folder, &others) }
        });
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
            prefix_removal: PrefixRemoval::Keep,
            scan: None,
            error: None,
            rescan: None,
        }
    }

    /// Removes the install and closes the dialog, or says why it can't and stays open.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let refusal = match (&self.removal, &self.scan) {
            (Removal::ListOnly, _) => None,
            (Removal::DeleteFolder(_), None) => Some(t("remove.checking")),
            (Removal::DeleteFolder(LinkedFiles::Keep), Some(scan)) => {
                scan.refusal.clone().or_else(|| scan.parent_linked.clone())
            }
            (Removal::DeleteFolder(LinkedFiles::Delete), Some(scan)) => {
                scan.refusal.clone().or_else(|| scan.linked.clone().err())
            }
        };
        let reason = refusal.or_else(|| self.games.read(cx).busy_reason(&self.install.id));
        if let Some(reason) = reason {
            self.error = Some(reason);
            cx.notify();
            return;
        }

        if self.removal != Removal::DeleteFolder(LinkedFiles::Delete) {
            self.remove(Shown::default(), window, cx);
            return;
        }

        if self.rescan.is_some() {
            return;
        }

        let folder = self.install.folder.clone();
        let others = self.games.read(cx).other_folders(&self.install.id, cx);
        let rescanned = cx.background_spawn(async move { scan(&folder, &others) });
        self.rescan = Some(cx.spawn_in(window, async move |this, cx| {
            let rescanned = rescanned.await;
            this.update_in(cx, |this, window, cx| {
                this.rescan = None;
                this.delete_as_shown(rescanned, window, cx);
            })
            .ok();
        }));
    }

    /// Deletes through the links the dialog showed, or shows the new ones if they changed.
    fn delete_as_shown(
        &mut self,
        rescanned: Scan,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(shown) = &self.scan else {
            return;
        };

        let rescanned = Scan { prefix: shown.prefix.clone(), ..rescanned };
        if rescanned != *shown {
            self.scan = Some(rescanned);
            self.error = Some(game_error_text(&GameError::LinksChanged));
            cx.notify();
            return;
        }

        if let Ok(links) = rescanned.linked {
            let shown = Shown { folder: rescanned.canonical, links };
            self.remove(shown, window, cx);
        }
    }

    fn remove(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (install, removal) = (self.install.clone(), self.removal);
        let prefix = self
            .scan
            .as_ref()
            .and_then(|scan| scan.prefix.clone())
            .filter(|_| self.prefix_removal == PrefixRemoval::Delete);
        self.games.update(cx, |games, cx| {
            games.remove(&install, removal, prefix, shown, cx);
        });
        window.close_dialog(cx);
    }

    fn delete_warning(&self, cx: &Context<'_, Self>) -> AnyElement {
        let palette = tokens::palette(cx);
        let Some(scan) = &self.scan else {
            return div()
                .text_color(palette.text_secondary)
                .child(text!(t("remove.checking")))
                .into_any_element();
        };

        let linked = match self.removal {
            Removal::DeleteFolder(linked) => linked,
            Removal::ListOnly => LinkedFiles::Keep,
        };

        // A linked folder is a link like any other, so its files follow the second box.
        let folder_fate = if scan.folder_linked {
            linked
        } else {
            LinkedFiles::Delete
        };

        let folder = scan.canonical.display().to_string();
        let mut warning = v_flex()
            .id("remove-warning")
            .role(Role::Alert)
            .gap(tokens::BUTTON_GAP)
            .text_color(palette.critical)
            .child(text!(fate_text(&folder, folder_fate)));

        if let Some(refusal) = &scan.refusal {
            return warning.child(text!(refusal.clone())).into_any_element();
        }

        if let Some(reason) = scan
            .parent_linked
            .as_ref()
            .filter(|_| linked == LinkedFiles::Keep)
        {
            warning = warning.child(text!(reason.clone()));
        }

        match &scan.linked {
            Err(reason) if linked == LinkedFiles::Delete => {
                warning = warning.child(text!(reason.clone()));
            }
            Ok(links) if !links.is_empty() => {
                let targets: Vec<_> = links
                    .iter()
                    .map(|link| link.target.display().to_string())
                    .collect();
                warning = warning.child(text!(fate_text(&targets.join(", "), linked)));
            }
            _ => {}
        }

        if !scan.kept.is_empty() {
            warning = warning.child(text!(kept_text(&scan.kept)));
        }

        warning.into_any_element()
    }

    /// Should the dialog offer to delete the files behind the links too?
    fn offers_linked(&self) -> bool {
        self.removal != Removal::ListOnly
            && self.scan.as_ref().is_some_and(|scan| {
                scan.refusal.is_none()
                    && (scan.folder_linked
                        || scan.parent_linked.is_some()
                        || !matches!(&scan.linked, Ok(links) if links.is_empty()))
            })
    }
}

/// Says whether the game files in `folder` go or stay.
fn fate_text(folder: &str, fate: LinkedFiles) -> String {
    let key = match fate {
        LinkedFiles::Delete => "remove.delete_warning",
        LinkedFiles::Keep => "remove.description",
    };

    tf(key, &[("folder", &folder)])
}

/// Names what stays, the first few by name and the rest as a count.
fn kept_text(kept: &[String]) -> String {
    let names = kept.iter().take(KEPT_SHOWN).cloned().collect::<Vec<_>>();
    let names = names.join(", ");
    match kept.len().saturating_sub(KEPT_SHOWN) {
        0 => tf("remove.kept", &[("names", &names)]),
        more => tp("remove.kept_more", more, &[("names", &names)]),
    }
}

/// The prefix Compass made for the install, never one the user pointed elsewhere.
fn own_prefix(install: &Install, data_dir: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }

    let prefixes = prefixes_dir(data_dir);
    let options = install.linux.known()?;
    let prefix = options.prefix_dir(&prefixes, &install.id.0);

    prefix.starts_with(&prefixes).then_some(prefix)
}

fn scan(folder: &Path, others: &[PathBuf]) -> Scan {
    let others = OtherInstalls::new(others.to_vec());
    let canonical = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    let folder_linked = game::is_linked(folder);
    let parent_linked = if folder_linked {
        None
    } else {
        game::refuse_linked_folder(folder)
            .err()
            .map(|error| game_error_text(&error))
    };
    let refuse = |error: GameError| {
        tracing::debug!("won't delete {}: {error}", canonical.display());
        Scan {
            canonical: canonical.clone(),
            kept: Vec::new(),
            refusal: Some(game_error_text(&error)),
            folder_linked,
            parent_linked: parent_linked.clone(),
            linked: Ok(Vec::new()),
            prefix: None,
        }
    };

    let opened = game::Install::open(folder).and_then(|install| {
        install.check_deletable()?;

        // Removing only the link leaves the other install's files alone.
        if !folder_linked {
            game::refuse_listed(install.folder(), &others)?;
        }

        let entries = game::split_entries(install.folder(), install.region())?;

        Ok((install, entries))
    });

    let (install, entries) = match opened {
        Ok(opened) => opened,
        Err(error) => return refuse(error),
    };

    let mut kept: Vec<_> = entries
        .other
        .iter()
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    kept.sort();

    let linked = linked_targets(&install, folder_linked.then_some(folder), &others);

    Scan {
        canonical,
        kept,
        refusal: None,
        folder_linked,
        parent_linked,
        linked,
        prefix: None,
    }
}

/// The links a delete of the linked files goes through, or why it's refused.
///
/// `linked_folder` is the listed folder when it's a link itself.
fn linked_targets(
    install: &game::Install,
    linked_folder: Option<&Path>,
    others: &OtherInstalls,
) -> Result<Vec<FollowedLink>, String> {
    let checked = linked_folder.map_or(Ok(()), |folder| game::refuse_listed(folder, others));

    checked
        .and_then(|()| install.delete_links(others))
        .map_err(|error| {
            tracing::debug!("won't delete what links lead to: {error}");
            game_error_text(&error)
        })
}

impl Render for RemoveInstall {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let deleting = self.removal != Removal::ListOnly;
        let folder = self.install.folder.display().to_string();
        let body = if deleting {
            self.delete_warning(cx)
        } else {
            div()
                .id("remove-description")
                .text_color(palette.text_secondary)
                .child(text!(tf("remove.description", &[("folder", &folder)])))
                .into_any_element()
        };

        v_flex()
            .gap(tokens::CARD_PAD)
            .child(div().id("remove-message").child(text!(tf(
                "remove.uninstall_message",
                &[("folder", &folder)]
            ))))
            .child(body)
            .child(
                Checkbox::new("remove-delete-folder")
                    .label(t("remove.delete_folder"))
                    .checked(deleting)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.removal = if *checked {
                            Removal::DeleteFolder(LinkedFiles::Keep)
                        } else {
                            Removal::ListOnly
                        };
                        this.error = None;
                        cx.notify();
                    })),
            )
            .when(self.offers_linked(), |el| {
                el.child(
                    Checkbox::new("remove-delete-linked")
                        .label(t("remove.delete_linked"))
                        .checked(self.removal == Removal::DeleteFolder(LinkedFiles::Delete))
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            let linked = if *checked {
                                LinkedFiles::Delete
                            } else {
                                LinkedFiles::Keep
                            };
                            this.removal = Removal::DeleteFolder(linked);
                            this.error = None;
                            cx.notify();
                        })),
                )
            })
            .when(
                self.scan.as_ref().is_some_and(|scan| scan.prefix.is_some()),
                |el| {
                    el.child(
                        Checkbox::new("remove-delete-prefix")
                            .label(t("remove.delete_prefix"))
                            .checked(self.prefix_removal == PrefixRemoval::Delete)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.prefix_removal = if *checked {
                                    PrefixRemoval::Delete
                                } else {
                                    PrefixRemoval::Keep
                                };
                                cx.notify();
                            })),
                    )
                },
            )
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .id("remove-error")
                        .role(Role::Alert)
                        .text_color(palette.critical)
                        .child(text!(error)),
                )
            })
    }
}

pub(crate) fn open(install: Install, games: Entity<Games>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }

    let title = tf("remove.uninstall_title", &[("name", &install.name)]);
    let body = cx.new(|cx| RemoveInstall::new(install, games, cx));
    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let confirm = body.clone();
        let buttons = h_flex()
            .gap(tokens::BUTTON_GAP)
            .child(
                PillButton::standard("remove-confirm", t("remove.uninstall")).on_click(
                    move |_, window, cx| {
                        confirm.update(cx, |body, cx| body.confirm(window, cx));
                    },
                ),
            )
            .child(
                PillButton::accent("remove-cancel", t("remove.cancel"))
                    .compact()
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );

        dialog_shell(
            dialog.w(width),
            DialogTheme::Error,
            title.clone(),
            body.clone(),
            buttons,
            cx,
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_names_a_few_kept_entries_and_counts_the_rest() {
        let few = ["notes.txt".to_owned(), "OtherGame".to_owned()];
        assert_eq!(
            kept_text(&few),
            tf("remove.kept", &[("names", &"notes.txt, OtherGame")]),
            "few"
        );

        let many: Vec<_> = (1..=8).map(|n| format!("f{n}")).collect();
        assert_eq!(
            kept_text(&many),
            tp(
                "remove.kept_more",
                2,
                &[("names", &"f1, f2, f3, f4, f5, f6")]
            ),
            "many"
        );
    }
}
