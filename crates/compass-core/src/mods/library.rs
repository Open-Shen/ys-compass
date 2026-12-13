use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

use super::ModsError;
use super::placement::CHAINLOAD_DIR;
use crate::game::starts_with_plain;

const MANIFEST: &str = "mod.toml";

/// Open Shen's renamed original DLL, and the folder chainloads go in.
const RESERVED_PROXY_NAMES: [&str; 2] = ["AstrolabeOrig.dll", CHAINLOAD_DIR];

/// A mod's folder name under `<data>/mods/`, checked to be exactly one name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModId(String);

impl TryFrom<String> for ModId {
    type Error = ModsError;

    fn try_from(id: String) -> Result<Self, ModsError> {
        if !is_bare_name(&id) {
            return Err(ModsError::BadId(id));
        }

        Ok(Self(id))
    }
}

impl From<ModId> for String {
    fn from(id: ModId) -> Self {
        id.0
    }
}

impl ModId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `mod.toml`: one table per way the mod can load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModManifest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<ProxyDll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chainload: Option<ChainloadDll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<CompanionProgram>,
}

/// A DLL the game loads by `name`, copied from `file` in the mod folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyDll {
    pub file: String,
    pub name: String,
}

/// A DLL the client patch loads from its `chainload` list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainloadDll {
    pub file: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionProgram {
    pub exe: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    pub start: CompanionStart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompanionStart {
    Before,
    After,
    /// The companion starts the game itself, as an fps unlocker does.
    Wrapping,
}

impl ModManifest {
    fn files(&self) -> impl Iterator<Item = &str> {
        let proxy = self.proxy.as_ref().map(|proxy| proxy.file.as_str());
        let chainload = self
            .chainload
            .as_ref()
            .map(|chainload| chainload.file.as_str());
        let companion = self
            .companion
            .as_ref()
            .map(|companion| companion.exe.as_str());

        proxy.into_iter().chain(chainload).chain(companion)
    }

    /// Mod files on disk are a trust boundary: nothing may point outside the mod's folder.
    fn validate(&self, dir: &Path) -> Result<(), ModsError> {
        for file in self.files() {
            if !stays_inside(file) {
                return Err(ModsError::BadPath(file.to_owned()));
            }

            if !dir.join(file).is_file() {
                return Err(ModsError::MissingFile(file.to_owned()));
            }
        }

        let Some(proxy) = &self.proxy else {
            return Ok(());
        };

        if !is_bare_name(&proxy.name) {
            return Err(ModsError::BadPath(proxy.name.clone()));
        }

        let reserved = RESERVED_PROXY_NAMES
            .iter()
            .any(|name| proxy.name.eq_ignore_ascii_case(name));
        if reserved {
            return Err(ModsError::ReservedName(proxy.name.clone()));
        }

        Ok(())
    }
}

fn stays_inside(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn is_bare_name(name: &str) -> bool {
    stays_inside(name) && Path::new(name).components().count() == 1
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mod {
    pub id: ModId,
    pub dir: PathBuf,
    pub manifest: ModManifest,
}

/// The known third-party mods, filling in how they load around the file the user brought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    ReShade,
    GiDlss,
    FpsUnlocker,
    Xxmi,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::ReShade, Self::GiDlss, Self::FpsUnlocker, Self::Xxmi];

    pub fn manifest(self, main_file: &str) -> ModManifest {
        let file = main_file.to_owned();
        let proxy = |name: &str| Some(ProxyDll { file: file.clone(), name: name.to_owned() });
        let companion =
            |start| Some(CompanionProgram { exe: file.clone(), args: Vec::new(), start });
        let (name, proxy, chainload, companion) = match self {
            Self::ReShade => ("ReShade", proxy("dxgi.dll"), None, None),
            Self::GiDlss => (
                "gi-dlss",
                proxy("Astrolabe.dll"),
                Some(ChainloadDll { file: file.clone() }),
                None,
            ),
            Self::FpsUnlocker => (
                "FPS unlocker",
                None,
                None,
                companion(CompanionStart::Wrapping),
            ),
            Self::Xxmi => ("XXMI", None, None, companion(CompanionStart::Before)),
        };

        ModManifest { name: name.to_owned(), proxy, chainload, companion }
    }

    /// Under Proton a `dxgi.dll` proxy fights DXVK's own, so the UI suggests vkBasalt.
    pub const fn collides_with_dxvk(self) -> bool {
        matches!(self, Self::ReShade)
    }
}

/// The mods kept in `<data>/mods/<id>/`, outside every game folder.
#[derive(Clone, Debug)]
pub struct ModLibrary {
    root: PathBuf,
}

impl ModLibrary {
    pub fn new(data_dir: &Path) -> Self {
        Self { root: data_dir.join("mods") }
    }

    /// Every mod with a readable `mod.toml`.
    ///
    /// A broken one is logged and left out.
    pub fn list(&self) -> Result<Vec<Mod>, ModsError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };

        let mut mods = Vec::new();
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let id = match ModId::try_from(name) {
                Ok(id) => id,
                Err(error) => {
                    warn!("skipping a folder in the mod library: {error}");
                    continue;
                }
            };
            match self.load(&id) {
                Ok(loaded) => mods.push(loaded),
                Err(error) => warn!("skipping mod {id}: {error}"),
            }
        }

        mods.sort_by(|left, right| left.id.cmp(&right.id));

        Ok(mods)
    }

    pub fn load(&self, id: &ModId) -> Result<Mod, ModsError> {
        let dir = self.root.join(id.as_str());
        let manifest: ModManifest = toml::from_str(&fs::read_to_string(dir.join(MANIFEST))?)?;
        manifest.validate(&dir)?;

        Ok(Mod { id: id.clone(), dir, manifest })
    }

    /// Copies a file, or a folder's contents, into a new mod folder and writes its `mod.toml`.
    pub fn add(
        &self,
        source: &Path,
        manifest: ModManifest,
        game_dirs: &[PathBuf],
        enabled: &[ModId],
    ) -> Result<Mod, ModsError> {
        fs::create_dir_all(&self.root)?;
        let canonical = dunce::canonicalize(source)?;
        if starts_with_plain(&dunce::canonicalize(&self.root)?, &canonical) {
            return Err(ModsError::SourceHoldsLibrary(source.to_path_buf()));
        }

        if source.is_dir() {
            let overlapped = game_dirs
                .iter()
                .filter_map(|game| dunce::canonicalize(game).ok())
                .find(|game| {
                    starts_with_plain(&canonical, game) || starts_with_plain(game, &canonical)
                });
            if let Some(game) = overlapped {
                return Err(ModsError::SourceOverlapsGame(game));
            }
        }

        let id = self.free_id(&manifest.name, enabled);
        let dir = self.root.join(id.as_str());
        fs::create_dir(&dir)?;

        let filled = fill(source, &dir, &manifest);
        if let Err(error) = filled {
            if let Err(cleanup) = fs::remove_dir_all(&dir) {
                warn!(
                    "can't remove the half-added mod {}: {cleanup}",
                    dir.display()
                );
            }

            return Err(error);
        }

        Ok(Mod { id, dir, manifest })
    }

    pub fn remove(&self, id: &ModId) -> Result<(), ModsError> {
        fs::remove_dir_all(self.root.join(id.as_str()))?;

        Ok(())
    }

    /// The name in lowercase with other runs as `-`, suffixed until no folder or install has it.
    fn free_id(&self, name: &str, enabled: &[ModId]) -> ModId {
        let mut slug = String::new();
        for character in name.chars() {
            if character.is_ascii_alphanumeric() {
                slug.push(character.to_ascii_lowercase());
            } else if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
        }

        let slug = match slug.trim_end_matches('-') {
            "" => "mod",
            trimmed => trimmed,
        };

        let mut candidate = slug.to_owned();
        let mut suffix = 2;
        while self.root.join(&candidate).exists()
            || enabled.iter().any(|id| id.as_str() == candidate)
        {
            candidate = format!("{slug}-{suffix}");
            suffix += 1;
        }

        ModId(candidate)
    }
}

fn fill(source: &Path, dir: &Path, manifest: &ModManifest) -> Result<(), ModsError> {
    if source.is_dir() {
        copy_dir(source, dir)?;
    } else {
        let Some(name) = source.file_name() else {
            return Err(ModsError::MissingFile(source.display().to_string()));
        };

        fs::copy(source, dir.join(name))?;
    }

    manifest.validate(dir)?;
    fs::write(dir.join(MANIFEST), toml::to_string(manifest)?)?;

    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), ModsError> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(ModsError::Symlink(entry.path()));
        }

        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Setup {
        temp: tempfile::TempDir,
        library: ModLibrary,
        downloads: PathBuf,
    }

    fn setup() -> Setup {
        let temp = tempfile::tempdir().expect("temp dir");
        let library = ModLibrary::new(&temp.path().join("data"));
        let downloads = temp.path().join("downloads");
        fs::create_dir_all(&downloads).expect("downloads");

        Setup { temp, library, downloads }
    }

    #[test]
    fn adding_a_file_with_a_preset_copies_it_and_writes_mod_toml() {
        let setup = setup();
        let source = setup.downloads.join("ReShade64.dll");
        fs::write(&source, "dll").expect("source");

        let added = setup
            .library
            .add(&source, Preset::ReShade.manifest("ReShade64.dll"), &[], &[])
            .expect("added");

        assert_eq!(added.id.as_str(), "reshade", "id from the name");
        assert!(added.dir.join("ReShade64.dll").is_file(), "file copied");
        assert!(source.is_file(), "source left alone");
        assert_eq!(
            setup.library.list().expect("lists"),
            [added],
            "reads back the same"
        );
    }

    #[test]
    fn a_folder_that_isnt_a_mod_doesnt_stop_the_list() {
        let setup = setup();
        let source = setup.downloads.join("ReShade64.dll");
        fs::write(&source, "dll").expect("source");
        let added = setup
            .library
            .add(&source, Preset::ReShade.manifest("ReShade64.dll"), &[], &[])
            .expect("added");
        fs::create_dir_all(setup.library.root.join("My Mods")).expect("stray folder");

        assert_eq!(setup.library.list().expect("lists"), [added]);
    }

    #[test]
    fn adding_a_folder_copies_its_contents() {
        let setup = setup();
        let source = setup.downloads.join("xxmi");
        fs::create_dir_all(source.join("Resources")).expect("folder");
        fs::write(source.join("XXMI Launcher.exe"), "exe").expect("exe");
        fs::write(source.join("Resources/data.bin"), "data").expect("nested");

        let added = setup
            .library
            .add(
                &source,
                Preset::Xxmi.manifest("XXMI Launcher.exe"),
                &[],
                &[],
            )
            .expect("added");

        assert!(
            added.dir.join("XXMI Launcher.exe").is_file(),
            "top-level file"
        );
        assert!(
            added.dir.join("Resources/data.bin").is_file(),
            "nested file"
        );
    }

    #[test]
    fn a_source_holding_the_library_is_refused() {
        let setup = setup();
        fs::create_dir_all(setup.temp.path().join("data/mods")).expect("library");
        fs::write(setup.temp.path().join("a.exe"), "exe").expect("exe");

        let refused =
            setup
                .library
                .add(setup.temp.path(), Preset::Xxmi.manifest("a.exe"), &[], &[]);

        assert!(
            matches!(refused, Err(ModsError::SourceHoldsLibrary(_))),
            "refused: {refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_a_source_folder_is_refused_and_leaves_nothing() {
        let setup = setup();
        let source = setup.downloads.join("xxmi");
        fs::create_dir_all(&source).expect("folder");
        fs::write(source.join("XXMI Launcher.exe"), "exe").expect("exe");
        std::os::unix::fs::symlink(&setup.downloads, source.join("loop")).expect("symlink");

        let refused = setup.library.add(
            &source,
            Preset::Xxmi.manifest("XXMI Launcher.exe"),
            &[],
            &[],
        );

        assert!(
            matches!(refused, Err(ModsError::Symlink(_))),
            "refused: {refused:?}"
        );
        assert!(
            setup.library.list().expect("lists").is_empty(),
            "no mod left behind"
        );
    }

    #[test]
    fn proxy_names_compass_manages_are_refused() {
        let setup = setup();
        let source = setup.downloads.join("a.dll");
        fs::write(&source, "dll").expect("source");

        for name in ["AstrolabeOrig.dll", "astrolabeorig.DLL", "mods", "MODS"] {
            let mut manifest = Preset::ReShade.manifest("a.dll");
            manifest.proxy = Some(ProxyDll { file: "a.dll".to_owned(), name: name.to_owned() });

            let refused = setup.library.add(&source, manifest, &[], &[]);

            assert!(
                matches!(refused, Err(ModsError::ReservedName(_))),
                "{name} refused: {refused:?}"
            );
        }
    }

    #[test]
    fn a_manifest_naming_a_missing_file_is_refused_and_leaves_nothing() {
        let setup = setup();
        let source = setup.downloads.join("other.dll");
        fs::write(&source, "dll").expect("source");

        let refused = setup
            .library
            .add(&source, Preset::GiDlss.manifest("gi_dlss.dll"), &[], &[]);

        assert!(
            matches!(refused, Err(ModsError::MissingFile(_))),
            "refused: {refused:?}"
        );
        assert!(
            setup.library.list().expect("lists").is_empty(),
            "no mod left behind"
        );
    }

    #[test]
    fn paths_that_leave_the_mod_folder_are_refused() {
        let setup = setup();
        let source = setup.downloads.join("a.dll");
        fs::write(&source, "dll").expect("source");
        let mut climbing = Preset::ReShade.manifest("a.dll");
        climbing.proxy = Some(ProxyDll {
            file: "a.dll".to_owned(),
            name: "../evil.dll".to_owned(),
        });

        let refused = setup.library.add(&source, climbing, &[], &[]);

        assert!(
            matches!(refused, Err(ModsError::BadPath(_))),
            "refused: {refused:?}"
        );
        assert!(
            matches!(
                setup
                    .library
                    .add(&source, Preset::ReShade.manifest("../a.dll"), &[], &[]),
                Err(ModsError::BadPath(_))
            ),
            "file outside the folder"
        );
    }

    #[test]
    fn mod_ids_that_arent_one_folder_name_are_refused() {
        for bad in ["", ".", "..", "../x", "a/b", "/abs"] {
            let parsed: Result<ModId, _> = serde_json::from_value(serde_json::json!(bad));
            assert!(parsed.is_err(), "{bad:?} refused");
        }

        let parsed: ModId = serde_json::from_value(serde_json::json!("reshade")).expect("parses");
        assert_eq!(parsed.as_str(), "reshade", "plain name kept");
    }

    #[test]
    fn a_folder_that_is_holds_or_sits_in_a_game_folder_is_refused() {
        let setup = setup();
        let games = setup.temp.path().join("games");
        let game = games.join("Genshin Impact");
        fs::create_dir_all(game.join("ReShade")).expect("game folder");
        fs::write(game.join("ReShade/ReShade64.dll"), "dll").expect("dll");
        fs::write(game.join("ReShade64.dll"), "dll").expect("dll");
        fs::write(games.join("ReShade64.dll"), "dll").expect("dll");
        let game_dirs = [game.clone()];

        for source in [&game, &games, &game.join("ReShade")] {
            let refused = setup.library.add(
                source,
                Preset::ReShade.manifest("ReShade64.dll"),
                &game_dirs,
                &[],
            );

            assert!(
                matches!(refused, Err(ModsError::SourceOverlapsGame(_))),
                "{} refused: {refused:?}",
                source.display()
            );
        }

        assert!(
            setup.library.list().expect("lists").is_empty(),
            "no mod left behind"
        );

        let file = setup.library.add(
            &game.join("ReShade64.dll"),
            Preset::ReShade.manifest("ReShade64.dll"),
            &game_dirs,
            &[],
        );
        assert!(file.is_ok(), "a single file from the game folder: {file:?}");
    }

    #[test]
    fn an_id_an_install_still_enables_is_never_handed_out() {
        let setup = setup();
        let source = setup.downloads.join("ReShade64.dll");
        fs::write(&source, "dll").expect("source");
        let enabled = [ModId("reshade".to_owned())];

        let added = setup
            .library
            .add(
                &source,
                Preset::ReShade.manifest("ReShade64.dll"),
                &[],
                &enabled,
            )
            .expect("added");

        assert_eq!(added.id.as_str(), "reshade-2");
    }

    #[test]
    fn a_name_clash_gets_a_numbered_id() {
        let setup = setup();
        let source = setup.downloads.join("ReShade64.dll");
        fs::write(&source, "dll").expect("source");

        let first = setup
            .library
            .add(&source, Preset::ReShade.manifest("ReShade64.dll"), &[], &[]);
        let second =
            setup
                .library
                .add(&source, Preset::ReShade.manifest("ReShade64.dll"), &[], &[]);

        assert_eq!(first.expect("first").id.as_str(), "reshade", "first id");
        assert_eq!(
            second.expect("second").id.as_str(),
            "reshade-2",
            "second id"
        );
        assert_eq!(
            setup.library.free_id("FPS unlocker!", &[]).as_str(),
            "fps-unlocker",
            "slug"
        );
        assert_eq!(
            setup.library.free_id("!!", &[]).as_str(),
            "mod",
            "nothing left to slug"
        );
    }
}
