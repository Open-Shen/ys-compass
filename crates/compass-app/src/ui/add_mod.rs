//! The Add a mod dialog: a preset or a hand-described mod, and the file it copies in.

use std::path::{Path, PathBuf};

use compass_core::mods::{
    ChainloadDll, CompanionProgram, CompanionStart, ModId, ModLibrary, ModManifest, ModsError,
    Preset, ProxyDll, Target,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, PathPromptOptions, Role, WeakEntity, Window, div, text};
use tracing::debug;

use super::add_install::DIALOG_REM;
use super::field;
use super::mods::{ModsPage, loads_on};
use crate::i18n::{t, tf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Proxy,
    Chainload,
    Companion,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Proxy, Self::Chainload, Self::Companion];

    fn label(self) -> String {
        match self {
            Self::Proxy => t("mods.add_kind_proxy"),
            Self::Chainload => t("mods.kind_chainload"),
            Self::Companion => t("mods.kind_companion"),
        }
    }
}

const STARTS: [CompanionStart; 3] = [
    CompanionStart::Before,
    CompanionStart::After,
    CompanionStart::Wrapping,
];

fn start_label(start: CompanionStart) -> String {
    match start {
        CompanionStart::Before => t("mods.add_start_before"),
        CompanionStart::After => t("mods.add_start_after"),
        CompanionStart::Wrapping => t("mods.add_start_wrapping"),
    }
}

fn preset_label(preset: Option<Preset>) -> String {
    match preset {
        Some(preset) => preset.manifest("").name,
        None => t("mods.add_preset_other"),
    }
}

/// The manifest for a mod the user describes, loading `file` the one way picked.
///
/// A proxy with no name typed loads as the file's own name.
fn other_manifest(
    name: &str,
    kind: Kind,
    file: &str,
    loads_as: &str,
    start: CompanionStart,
) -> ModManifest {
    let file = file.to_owned();
    let mut manifest = ModManifest {
        name: name.to_owned(),
        proxy: None,
        chainload: None,
        companion: None,
    };

    match kind {
        Kind::Proxy => {
            let name = if loads_as.is_empty() {
                file.clone()
            } else {
                loads_as.to_owned()
            };
            manifest.proxy = Some(ProxyDll { file, name });
        }
        Kind::Chainload => manifest.chainload = Some(ChainloadDll { file }),
        Kind::Companion => {
            manifest.companion = Some(CompanionProgram { exe: file, args: Vec::new(), start });
        }
    }

    manifest
}

fn error_text(error: &ModsError) -> String {
    match error {
        ModsError::MissingFile(file) => tf("mods.error_missing_file", &[("file", file)]),
        ModsError::Symlink(path) => tf("mods.error_symlink", &[("path", &path.display())]),
        ModsError::SourceHoldsLibrary(_) => t("mods.error_holds_library"),
        ModsError::SourceOverlapsGame(_) => t("mods.error_game_folder"),
        ModsError::ReservedName(name) => tf("mods.error_reserved", &[("name", name)]),
        ModsError::BadPath(name) => tf("mods.error_bad_name", &[("name", name)]),
        other => tf("mods.error_other", &[("error", other)]),
    }
}

/// What a new mod must keep clear of: every game folder, and every id an install enables.
#[derive(Clone)]
pub(super) struct Taken {
    pub(super) game_dirs: Vec<PathBuf>,
    pub(super) enabled: Vec<ModId>,
}

pub(crate) struct AddMod {
    page: WeakEntity<ModsPage>,
    library: ModLibrary,
    /// The install's target, to say where a mod that doesn't load on it shows.
    target: Target,
    taken: Taken,
    /// `None` is Other.
    preset: Option<Preset>,
    file: Option<PathBuf>,
    whole_folder: bool,
    name: Entity<InputState>,
    kind: Kind,
    loads_as: Entity<InputState>,
    start: CompanionStart,
    error: Option<String>,
    adding: bool,
}

impl AddMod {
    fn new(
        page: WeakEntity<ModsPage>,
        library: ModLibrary,
        target: Target,
        taken: Taken,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self {
            page,
            library,
            target,
            taken,
            preset: Some(Preset::ReShade),
            file: None,
            whole_folder: false,
            name: cx.new(|cx| InputState::new(window, cx)),
            kind: Kind::Proxy,
            loads_as: cx.new(|cx| InputState::new(window, cx)),
            start: CompanionStart::Before,
            error: None,
            adding: false,
        }
    }

    fn browse(window: &mut Window, cx: &mut Context<'_, Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });

        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            this.update_in(cx, |this, window, cx| {
                let file_name = file_name(&path);
                this.loads_as.update(cx, |input, cx| {
                    input.set_placeholder(file_name, window, cx);
                });

                this.file = Some(path);
                this.whole_folder = false;
                this.error = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Copies the mod in off the UI thread, then closes the dialog or shows why it can't.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.adding {
            return;
        }

        let Some(file) = self.file.clone() else {
            self.error = Some(t("mods.add_file_missing"));
            cx.notify();
            return;
        };

        let main_file = file_name(&file);
        let manifest = if let Some(preset) = self.preset {
            preset.manifest(&main_file)
        } else {
            let name = self.name.read(cx).value().trim().to_owned();
            if name.is_empty() {
                self.error = Some(t("mods.add_name_missing"));
                cx.notify();
                return;
            }

            let loads_as = self.loads_as.read(cx).value().trim().to_owned();
            other_manifest(&name, self.kind, &main_file, &loads_as, self.start)
        };

        let source = match file.parent() {
            Some(folder) if self.whole_folder => folder.to_owned(),
            _ => file,
        };

        let (library, taken) = (self.library.clone(), self.taken.clone());
        let added = cx.background_spawn(async move {
            library.add(&source, manifest, &taken.game_dirs, &taken.enabled)
        });
        self.adding = true;
        self.error = None;
        cx.notify();

        let (page, target) = (self.page.clone(), self.target);
        cx.spawn_in(window, async move |this, cx| {
            let added = added.await;
            page.update(cx, ModsPage::refresh).ok();
            this.update_in(cx, |this, window, cx| {
                this.adding = false;
                match added {
                    Ok(added) => {
                        if !loads_on(&added, target) {
                            let text = tf("mods.add_hidden", &[("name", &added.manifest.name)]);
                            window.push_notification(Notification::info(text), cx);
                        }
                        window.close_dialog(cx);
                    }
                    Err(error) => {
                        debug!("refused the mod: {error}");
                        this.error = Some(error_text(&error));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

impl Render for AddMod {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let choices: Vec<Option<Preset>> =
            Preset::ALL.into_iter().map(Some).chain([None]).collect();
        let preset_index = choices.iter().position(|choice| *choice == self.preset);
        let presets = RadioGroup::horizontal("mod-preset")
            .children(choices.iter().map(|choice| preset_label(*choice)))
            .selected_index(preset_index)
            .on_change(cx.listener(move |this, index: &usize, _, cx| {
                this.preset = choices[*index];
                this.error = None;
                cx.notify();
            }));

        let dxvk = cfg!(target_os = "linux") && self.preset.is_some_and(Preset::collides_with_dxvk);
        let muted = cx.theme().muted_foreground;

        v_flex()
            .gap_4()
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(text!(t("mods.add_hint"))),
            )
            .child(field(
                "mod-preset-group",
                t("mods.add_preset"),
                None,
                presets.into_any_element(),
                cx,
            ))
            .when(dxvk, |el| {
                el.child(
                    div()
                        .id("mod-dxvk")
                        .text_xs()
                        .text_color(muted)
                        .child(text!(t("mods.add_dxvk"))),
                )
            })
            .when(self.preset.is_none(), |el| el.child(self.other_fields(cx)))
            .child(self.file_field(cx))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("mod-add-cancel")
                            .label(t("mods.cancel"))
                            .disabled(self.adding)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("mod-add-confirm")
                            .primary()
                            .label(t("mods.add_confirm"))
                            .loading(self.adding)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}

impl AddMod {
    fn other_fields(&self, cx: &Context<'_, Self>) -> AnyElement {
        let kind_index = Kind::ALL.iter().position(|kind| *kind == self.kind);
        let kinds = RadioGroup::horizontal("mod-kind")
            .children(Kind::ALL.map(Kind::label))
            .selected_index(kind_index)
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.kind = Kind::ALL[*index];
                cx.notify();
            }));

        let mut fields = v_flex()
            .gap_4()
            .child(field(
                "mod-name-group",
                t("mods.add_name"),
                None,
                Input::new(&self.name)
                    .aria_label(t("mods.add_name"))
                    .into_any_element(),
                cx,
            ))
            .child(field(
                "mod-kind-group",
                t("mods.add_kind"),
                None,
                kinds.into_any_element(),
                cx,
            ));

        match self.kind {
            Kind::Proxy => {
                fields = fields.child(field(
                    "mod-loads-as-group",
                    t("mods.add_loads_as"),
                    Some(t("mods.add_loads_as_hint")),
                    Input::new(&self.loads_as)
                        .aria_label(t("mods.add_loads_as"))
                        .into_any_element(),
                    cx,
                ));
            }
            Kind::Companion => {
                let start_index = STARTS.iter().position(|start| *start == self.start);
                let starts = RadioGroup::horizontal("mod-start")
                    .children(STARTS.map(start_label))
                    .selected_index(start_index)
                    .on_change(cx.listener(|this, index: &usize, _, cx| {
                        this.start = STARTS[*index];
                        cx.notify();
                    }));
                fields = fields.child(field(
                    "mod-start-group",
                    t("mods.add_start"),
                    None,
                    starts.into_any_element(),
                    cx,
                ));
            }
            Kind::Chainload => {}
        }

        fields.into_any_element()
    }

    fn file_field(&self, cx: &Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let shown = self
            .file
            .as_ref()
            .map_or_else(|| t("mods.add_no_file"), |file| file.display().to_string());
        let folder = self
            .file
            .as_ref()
            .and_then(|file| file.parent())
            .map(|folder| folder.display().to_string());

        let row = h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(if self.file.is_some() {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    })
                    .child(text!(id = "mod-file-path", shown)),
            )
            .child(
                Button::new("mod-browse")
                    .icon(IconName::FolderOpen)
                    .label(t("mods.add_choose_file"))
                    .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx))),
            );

        v_flex()
            .gap_2()
            .child(field(
                "mod-file-group",
                t("mods.add_file"),
                None,
                row.into_any_element(),
                cx,
            ))
            .when_some(folder, |el, folder| {
                el.child(
                    Checkbox::new("mod-whole-folder")
                        .label(tf("mods.add_whole_folder", &[("folder", &folder)]))
                        .checked(self.whole_folder)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.whole_folder = *on;
                            cx.notify();
                        })),
                )
            })
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .id("mod-add-error")
                        .role(Role::Alert)
                        .text_xs()
                        .text_color(theme.danger)
                        .child(text!(error)),
                )
            })
            .into_any_element()
    }
}

/// Opens the dialog over the window.
pub(super) fn open(
    page: WeakEntity<ModsPage>,
    library: ModLibrary,
    target: Target,
    taken: Taken,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }

    let panel = cx.new(|cx| AddMod::new(page, library, target, taken, window, cx));
    let width = window.rem_size() * DIALOG_REM;
    window.open_dialog(cx, move |dialog, _, cx| {
        let adding = panel.read(cx).adding;
        dialog
            .title(t("mods.add_title"))
            .w(width)
            .close_button(!adding)
            .keyboard(!adding)
            .overlay_closable(!adding)
            .child(panel.clone())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_with_no_name_typed_loads_as_its_file() {
        let manifest = other_manifest(
            "Tweaks",
            Kind::Proxy,
            "tweaks.dll",
            "",
            CompanionStart::Before,
        );

        let proxy = ProxyDll {
            file: "tweaks.dll".to_owned(),
            name: "tweaks.dll".to_owned(),
        };
        assert_eq!(manifest.proxy, Some(proxy), "proxy");
        assert_eq!(manifest.chainload, None, "chainload");
        assert_eq!(manifest.companion, None, "companion");
    }

    #[test]
    fn each_kind_fills_only_its_own_table() {
        let proxy = other_manifest(
            "A",
            Kind::Proxy,
            "a.dll",
            "d3d11.dll",
            CompanionStart::Before,
        );
        assert_eq!(
            proxy.proxy.map(|proxy| proxy.name).as_deref(),
            Some("d3d11.dll")
        );

        let chainload = other_manifest("B", Kind::Chainload, "b.dll", "x", CompanionStart::Before);
        assert_eq!(
            chainload.chainload,
            Some(ChainloadDll { file: "b.dll".to_owned() })
        );
        assert_eq!(chainload.proxy, None, "a chainload ignores the proxy name");

        let companion = other_manifest("C", Kind::Companion, "c.exe", "", CompanionStart::After);
        let expected = CompanionProgram {
            exe: "c.exe".to_owned(),
            args: Vec::new(),
            start: CompanionStart::After,
        };
        assert_eq!(companion.companion, Some(expected));
    }
}
