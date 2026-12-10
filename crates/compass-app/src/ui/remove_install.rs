//! The body of the Remove install dialog: what goes, and the opt-in to delete the folder.

use compass_core::settings::Install;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Role, Window, div, text};

use crate::games::Removal;
use crate::i18n::{t, tf};

pub(crate) struct RemoveInstall {
    install: Install,
    removal: Removal,
}

impl RemoveInstall {
    pub(crate) fn new(install: Install) -> Self {
        Self { install, removal: Removal::ListOnly }
    }

    pub(crate) fn choice(&self) -> (Install, Removal) {
        (self.install.clone(), self.removal)
    }
}

impl Render for RemoveInstall {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let folder = self.install.folder.display().to_string();
        let theme = cx.theme();
        let deleting = self.removal == Removal::DeleteFolder;

        let body = if deleting {
            div()
                .id("remove-warning")
                .role(Role::Alert)
                .text_color(theme.danger)
                .child(text!(tf("remove.delete_warning", &[("folder", &folder)])))
        } else {
            div()
                .id("remove-description")
                .child(text!(tf("remove.description", &[("folder", &folder)])))
        };

        v_flex().gap_3().child(body.text_sm()).child(
            Checkbox::new("remove-delete-folder")
                .label(t("remove.delete_folder"))
                .checked(deleting)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.removal = if *checked {
                        Removal::DeleteFolder
                    } else {
                        Removal::ListOnly
                    };
                    cx.notify();
                })),
        )
    }
}
