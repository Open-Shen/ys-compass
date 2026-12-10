use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use super::launch::{LinuxOptions, find_on_path};
use super::{CompatError, steam};

/// A download extracts into `<tag>.partial` and is renamed once it's whole.
pub(super) const PARTIAL_SUFFIX: &str = ".partial";

/// The Proton builds Compass downloads, each from its own GitHub releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtonFamily {
    Ge,
    CachyOs,
    Em,
}

impl ProtonFamily {
    pub const ALL: [Self; 3] = [Self::Ge, Self::CachyOs, Self::Em];

    pub const fn repository(self) -> &'static str {
        match self {
            Self::Ge => "GloriousEggroll/proton-ge-custom",
            Self::CachyOs => "CachyOS/proton-cachyos",
            Self::Em => "BananaWorks07/Proton",
        }
    }

    /// The oldest build of the family known to run Genshin.
    pub const fn floor(self) -> &'static str {
        match self {
            Self::Ge => "10.26-proton-ge",
            Self::CachyOs => "10.0-20251222-proton-cachyos",
            Self::Em => "10.0-33-proton-em",
        }
    }

    /// Recognises a release tag or folder name: `GE-Proton10-26`, `cachyos-11.0-...`, `EM-10.0-37`.
    pub fn of(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if name.starts_with("ge-proton") || name.contains("proton-ge") {
            Some(Self::Ge)
        } else if name.contains("cachyos") {
            Some(Self::CachyOs)
        } else if name.starts_with("em-") || name.contains("proton-em") {
            Some(Self::Em)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunnerSource {
    Downloaded,
    Steam,
    SystemWine,
}

/// A Steam Linux Runtime a Proton build can ask for in its `toolmanifest.vdf`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SteamRuntime {
    Sniper,
    Steamrt4,
}

impl SteamRuntime {
    pub const ALL: [Self; 2] = [Self::Sniper, Self::Steamrt4];

    /// Also the runtime's folder name under the runtimes root.
    pub const fn edition(self) -> &'static str {
        match self {
            Self::Sniper => "steamrt3",
            Self::Steamrt4 => "steamrt4",
        }
    }

    /// Pinned, so a Valve layout change lands only with a code change.
    pub const fn version(self) -> &'static str {
        match self {
            Self::Sniper => "3.0.20261110.268881",
            Self::Steamrt4 => "4.0.20261110.268882",
        }
    }

    /// The Steam app id a `toolmanifest.vdf` names it by.
    const fn app_id(self) -> &'static str {
        match self {
            Self::Sniper => "1628350",
            Self::Steamrt4 => "4183110",
        }
    }

    fn of_proton(folder: &Path) -> Option<Self> {
        let path = folder.join("toolmanifest.vdf");
        match fs::read_to_string(&path) {
            Ok(manifest) => Self::required_by(&manifest),
            Err(error) => {
                debug!("no tool manifest at {}: {error}", path.display());
                None
            }
        }
    }

    /// Soldier or no tool id at all means the host, since only these two are pinned.
    fn required_by(manifest: &str) -> Option<Self> {
        let wanted = steam::vdf_values(manifest, "require_tool_appid");

        Self::ALL.into_iter().find(|runtime| {
            wanted
                .iter()
                .any(|app_id| app_id.trim() == runtime.app_id())
        })
    }
}

/// One Wine or Proton build.
///
/// `path` is the Proton folder, or the `wine` binary for system Wine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runner {
    pub name: String,
    pub path: PathBuf,
    pub source: RunnerSource,
    /// `None` runs Proton straight on the host.
    pub runtime: Option<SteamRuntime>,
}

impl Runner {
    pub fn id(&self) -> RunnerId {
        match self.source {
            RunnerSource::Downloaded => RunnerId::Downloaded(self.name.clone()),
            RunnerSource::Steam => RunnerId::Steam(self.path.clone()),
            RunnerSource::SystemWine => RunnerId::SystemWine,
        }
    }

    pub(super) fn proton_folder(path: PathBuf, source: RunnerSource) -> Option<Self> {
        if !path.join("proton").is_file() {
            return None;
        }

        let name = path.file_name()?.to_string_lossy().into_owned();
        let runtime = SteamRuntime::of_proton(&path);

        Some(Self { name, path, source, runtime })
    }
}

/// The runner an install picked, downloaded ones by name so the runners folder can move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerId {
    Downloaded(String),
    Steam(PathBuf),
    SystemWine,
}

/// The digit runs of a name, in order: `cachyos-11.0-20261015-slr` is `[11, 0, 20261015]`.
fn version(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter_map(|run| run.parse().ok())
        .collect()
}

/// The floor a runner falls below; `None` at or above it, or with no family or version.
pub fn below_floor(name: &str) -> Option<&'static str> {
    let family = ProtonFamily::of(name)?;
    let found = version(name);
    if found.is_empty() || found >= version(family.floor()) {
        return None;
    }

    Some(family.floor())
}

/// Every runner Compass can use: downloaded ones, Steam's Protons and system Wine.
///
/// Blocks on disk reads across every Steam library, so keep it off the UI thread.
pub fn list_runners(runners_dir: &Path) -> Vec<Runner> {
    let mut runners = downloaded_runners(runners_dir);
    runners.extend(steam::steam_runners_for_user());

    if let Some(wine) = find_on_path("wine") {
        runners.push(Runner {
            name: "System Wine".to_owned(),
            path: wine,
            source: RunnerSource::SystemWine,
            runtime: None,
        });
    }

    runners
}

fn downloaded_runners(runners_dir: &Path) -> Vec<Runner> {
    let entries = match fs::read_dir(runners_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            warn!("can't list runners in {}: {error}", runners_dir.display());
            return Vec::new();
        }
    };

    let mut runners: Vec<Runner> = entries
        .flatten()
        .filter(|entry| {
            !entry
                .file_name()
                .to_string_lossy()
                .ends_with(PARTIAL_SUFFIX)
        })
        .filter_map(|entry| Runner::proton_folder(entry.path(), RunnerSource::Downloaded))
        .collect();
    runners.sort_by(|left, right| left.name.cmp(&right.name));

    runners
}

/// Deletes a downloaded runner, refusing while any install still uses it.
///
/// `name` must be one `list_runners` gave, so it can't reach outside the runners folder.
pub fn delete_runner<'a>(
    runners_dir: &Path,
    name: &str,
    installs: impl IntoIterator<Item = (&'a str, &'a LinuxOptions)>,
) -> Result<(), CompatError> {
    let listed = downloaded_runners(runners_dir);
    if !listed.iter().any(|runner| runner.name == name) {
        return Err(CompatError::UnknownRunner(name.to_owned()));
    }

    let id = RunnerId::Downloaded(name.to_owned());
    if let Some((install, _)) = installs
        .into_iter()
        .find(|(_, options)| options.runner.as_ref() == Some(&id))
    {
        return Err(CompatError::RunnerInUse {
            runner: name.to_owned(),
            install: install.to_owned(),
        });
    }

    fs::remove_dir_all(runners_dir.join(name))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proton(folder: &Path) {
        fs::create_dir_all(folder).expect("runner folder");
        fs::write(folder.join("proton"), "").expect("proton script");
    }

    #[test]
    fn versions_are_the_digit_runs_of_the_name() {
        assert_eq!(version("GE-Proton10-26"), [10, 26], "GE tag");
        assert_eq!(
            version("cachyos-11.0-20261015-slr"),
            [11, 0, 20_261_015],
            "CachyOS tag"
        );
        assert_eq!(version("EM-10.0-37-HDR"), [10, 0, 37], "EM tag");
        assert!(version("Proton - Experimental").is_empty(), "no digits");
    }

    #[test]
    fn runners_below_their_family_floor_are_flagged() {
        assert_eq!(
            below_floor("GE-Proton10-25"),
            Some("10.26-proton-ge"),
            "GE below"
        );
        assert_eq!(
            below_floor("GE-Proton9-27"),
            Some("10.26-proton-ge"),
            "GE major below"
        );
        assert_eq!(below_floor("GE-Proton10-26"), None, "GE at the floor");
        assert_eq!(below_floor("GE-Proton11-17"), None, "GE above");
        assert_eq!(
            below_floor("cachyos-10.0-20251221-slr"),
            Some("10.0-20251222-proton-cachyos"),
            "CachyOS below"
        );
        assert_eq!(
            below_floor("cachyos-11.0-20261015-slr"),
            None,
            "CachyOS above"
        );
        assert_eq!(
            below_floor("EM-10.0-32"),
            Some("10.0-33-proton-em"),
            "EM below"
        );
        assert_eq!(below_floor("EM-10.0-37-HDR"), None, "EM above");
    }

    #[test]
    fn runners_without_a_family_or_version_are_never_flagged() {
        assert_eq!(below_floor("Proton 9.0 (Beta)"), None, "Steam's own Proton");
        assert_eq!(
            below_floor("proton-cachyos-slr"),
            None,
            "distro package with no version"
        );
    }

    #[test]
    fn only_folders_with_a_proton_script_count_as_downloaded_runners() {
        let runners_dir = tempfile::tempdir().expect("temp dir");
        for name in ["GE-Proton11-17", "EM-10.0-37-HDR"] {
            fs::create_dir_all(runners_dir.path().join(name)).expect("runner folder");
            fs::write(runners_dir.path().join(name).join("proton"), "").expect("proton script");
        }

        fs::create_dir_all(runners_dir.path().join("half-downloaded")).expect("partial folder");

        let names: Vec<String> = downloaded_runners(runners_dir.path())
            .into_iter()
            .map(|runner| runner.name)
            .collect();

        assert_eq!(
            names,
            ["EM-10.0-37-HDR", "GE-Proton11-17"],
            "sorted, partial skipped"
        );
    }

    #[test]
    fn deleting_a_runner_an_install_uses_is_refused_with_its_name() {
        let runners_dir = tempfile::tempdir().expect("temp dir");
        proton(&runners_dir.path().join("GE-Proton11-17"));
        let options = LinuxOptions {
            runner: Some(RunnerId::Downloaded("GE-Proton11-17".to_owned())),
            ..LinuxOptions::default()
        };
        let other = LinuxOptions::default();

        let refused = delete_runner(
            runners_dir.path(),
            "GE-Proton11-17",
            [("Other", &other), ("Main", &options)],
        );

        let refused_by = match &refused {
            Err(CompatError::RunnerInUse { install, .. }) => Some(install.as_str()),
            _ => None,
        };
        assert_eq!(
            refused_by,
            Some("Main"),
            "refused with the install's name: {refused:?}"
        );
        assert!(
            runners_dir.path().join("GE-Proton11-17").exists(),
            "folder kept"
        );

        delete_runner(runners_dir.path(), "GE-Proton11-17", [("Other", &other)])
            .expect("unused runner deletes");
        assert!(
            !runners_dir.path().join("GE-Proton11-17").exists(),
            "folder removed"
        );
    }

    #[test]
    fn deleting_anything_but_a_listed_runner_is_refused() {
        let temp = tempfile::tempdir().expect("temp dir");
        let runners_dir = temp.path().join("runners");
        proton(&runners_dir.join("GE-Proton11-17"));
        fs::write(temp.path().join("compass.toml"), "").expect("a data file beside the runners");
        fs::create_dir_all(runners_dir.join("not-a-runner")).expect("folder with no proton");

        for name in ["", ".", "..", "../runners", "not-a-runner", "missing"] {
            let refused = delete_runner(&runners_dir, name, []);
            assert!(
                matches!(refused, Err(CompatError::UnknownRunner(_))),
                "{name:?} refused: {refused:?}"
            );
        }

        let outside = temp.path().display().to_string();
        assert!(
            delete_runner(&runners_dir, &outside, []).is_err(),
            "absolute path refused"
        );
        assert!(
            runners_dir.join("GE-Proton11-17").is_dir()
                && temp.path().join("compass.toml").is_file(),
            "nothing deleted"
        );
    }

    #[test]
    fn a_download_still_in_progress_is_not_listed() {
        let runners_dir = tempfile::tempdir().expect("temp dir");
        proton(&runners_dir.path().join("GE-Proton11-17.partial"));

        assert!(
            downloaded_runners(runners_dir.path()).is_empty(),
            "partial folder skipped"
        );
    }

    #[test]
    fn tool_manifests_pick_the_steam_runtime_they_ask_for() {
        let sniper = include_str!("../../tests/fixtures/toolmanifest-ge10.vdf");
        let steamrt4 = include_str!("../../tests/fixtures/toolmanifest-ge11.vdf");
        let soldier = "\"manifest\"\n{\n  \"require_tool_appid\" \"1391110\"\n}\n";
        let no_runtime = "\"manifest\"\n{\n  \"commandline\" \"/proton %verb%\"\n}\n";

        assert_eq!(
            SteamRuntime::required_by(sniper),
            Some(SteamRuntime::Sniper),
            "GE-Proton10"
        );
        assert_eq!(
            SteamRuntime::required_by(steamrt4),
            Some(SteamRuntime::Steamrt4),
            "GE-Proton11"
        );
        assert_eq!(SteamRuntime::required_by(soldier), None, "soldier");
        assert_eq!(SteamRuntime::required_by(no_runtime), None, "no tool id");
        assert_eq!(SteamRuntime::required_by(""), None, "no manifest");
    }

    #[test]
    fn listing_reads_each_runners_tool_manifest() {
        let runners_dir = tempfile::tempdir().expect("temp dir");
        let folder = runners_dir.path().join("GE-Proton10-26");
        proton(&folder);
        fs::write(
            folder.join("toolmanifest.vdf"),
            include_str!("../../tests/fixtures/toolmanifest-ge10.vdf"),
        )
        .expect("manifest");

        let runtimes: Vec<Option<SteamRuntime>> = downloaded_runners(runners_dir.path())
            .into_iter()
            .map(|runner| runner.runtime)
            .collect();

        assert_eq!(
            runtimes,
            [Some(SteamRuntime::Sniper)],
            "runtime from the manifest"
        );
    }

    #[test]
    fn runner_ids_round_trip_through_toml() {
        for runner in [
            RunnerId::Downloaded("GE-Proton11-17".to_owned()),
            RunnerId::Steam(PathBuf::from("/steam/steamapps/common/Proton 9.0")),
            RunnerId::SystemWine,
        ] {
            let options = LinuxOptions { runner: Some(runner), ..LinuxOptions::default() };
            let text = toml::to_string(&options).expect("serialises");
            let back: LinuxOptions = toml::from_str(&text).expect("deserialises");
            assert_eq!(back, options, "round trip of {text}");
        }
    }
}
