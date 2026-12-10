use std::path::Path;

use super::{GameError, Version, VoicePack};
use crate::hyp::{Branch, BuildManifest, PatchManifest};

const GAME_CATEGORY: &str = "game";

/// What an update does to an install, given what's live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePlan {
    /// Live or newer, since an update never downgrades.
    UpToDate,
    Held,
    /// The installed version is in `diff_tags`.
    Patch {
        from: Version,
    },
    /// Too old to patch, or the version is unknown: repair against the live build.
    Repair,
}

/// A version hold stops updates but not play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hold {
    #[default]
    Off,
    On,
}

/// A Sophon manifest that belongs to one category (`game` or a voice pack code).
pub trait Categorized {
    fn matching_field(&self) -> &str;
}

impl Categorized for BuildManifest {
    fn matching_field(&self) -> &str {
        &self.matching_field
    }
}

impl Categorized for PatchManifest {
    fn matching_field(&self) -> &str {
        &self.matching_field
    }
}

pub fn update_plan(installed: Option<&Version>, live: &Branch, hold: Hold) -> UpdatePlan {
    if hold == Hold::On {
        return UpdatePlan::Held;
    }

    match installed {
        Some(version) if *version >= live.tag => UpdatePlan::UpToDate,
        Some(version) if live.diff_tags.contains(version) => UpdatePlan::Patch { from: *version },
        _ => UpdatePlan::Repair,
    }
}

/// The game manifest, then one per voice pack in `packs` order.
pub fn select_manifests<'a, M: Categorized>(
    manifests: &'a [M],
    packs: &[VoicePack],
) -> Result<Vec<&'a M>, GameError> {
    let fields = std::iter::once(GAME_CATEGORY).chain(packs.iter().map(|pack| pack.code()));
    fields
        .map(|field| {
            manifests
                .iter()
                .find(|manifest| manifest.matching_field() == field)
                .ok_or_else(|| GameError::ManifestMissing(field.to_owned()))
        })
        .collect()
}

/// Refuses when the volume holding `folder` has less than `needed` bytes free.
///
/// A volume that reports no size at all isn't blocked.
pub fn check_space(folder: &Path, needed: u64) -> Result<(), GameError> {
    let (available, total) = fischl::utils::get_disk_space(folder);
    if total == 0 {
        tracing::warn!(
            "{} reports no size, skipping the space check",
            folder.display()
        );
        return Ok(());
    }

    if available < needed {
        return Err(GameError::NoSpace { needed, available });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    fn live() -> Branch {
        serde_json::from_str(
            r#"{"package_id":"p","branch":"main","password":"x","tag":"7.2.0",
                "diff_tags":["7.1.0","7.0.0"],"categories":[]}"#,
        )
        .expect("test branch decodes")
    }

    fn manifests() -> Vec<BuildManifest> {
        ["zh-cn", "game", "en-us", "ja-jp", "ko-kr"]
            .into_iter()
            .map(|field| {
                serde_json::from_value(serde_json::json!({
                    "category_id": "1", "matching_field": field, "manifest": {"id": field},
                    "chunk_download": {"url_prefix": "c"}, "manifest_download": {"url_prefix": "m"},
                    "stats": {"compressed_size": "1", "uncompressed_size": "2"},
                }))
                .expect("test manifest decodes")
            })
            .collect()
    }

    #[test]
    fn a_version_in_diff_tags_is_patched() {
        let plan = update_plan(Some(&version("7.1.0")), &live(), Hold::Off);
        assert_eq!(
            plan,
            UpdatePlan::Patch { from: version("7.1.0") },
            "patchable"
        );
    }

    #[test]
    fn a_version_too_old_to_patch_is_repaired() {
        let plan = update_plan(Some(&version("6.3.0")), &live(), Hold::Off);
        assert_eq!(plan, UpdatePlan::Repair, "too old");
        assert_eq!(
            update_plan(None, &live(), Hold::Off),
            UpdatePlan::Repair,
            "unknown version"
        );
    }

    #[test]
    fn a_current_or_held_install_needs_nothing() {
        let current = update_plan(Some(&version("7.2.0")), &live(), Hold::Off);
        assert_eq!(current, UpdatePlan::UpToDate, "current");
        let held = update_plan(Some(&version("7.1.0")), &live(), Hold::On);
        assert_eq!(held, UpdatePlan::Held, "held");
    }

    #[test]
    fn an_install_newer_than_live_is_up_to_date() {
        let plan = update_plan(Some(&version("7.3.0")), &live(), Hold::Off);
        assert_eq!(plan, UpdatePlan::UpToDate, "never downgraded");
    }

    #[test]
    fn selection_puts_the_game_first_then_the_installed_packs() {
        let manifests = manifests();
        let picked = select_manifests(&manifests, &[VoicePack::Japanese, VoicePack::EnglishUs])
            .expect("all present");
        let fields: Vec<&str> = picked
            .iter()
            .map(|manifest| manifest.matching_field())
            .collect();
        assert_eq!(fields, ["game", "ja-jp", "en-us"], "order");
    }

    #[test]
    fn selection_fails_when_a_pack_is_missing_from_the_build() {
        let manifests: Vec<BuildManifest> = manifests()
            .into_iter()
            .filter(|manifest| manifest.matching_field != "ko-kr")
            .collect();
        let error = select_manifests(&manifests, &[VoicePack::Korean]).err();
        assert!(matches!(error, Some(GameError::ManifestMissing(ref field)) if field == "ko-kr"));
    }
}
