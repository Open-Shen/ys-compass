use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tracing::debug;

use super::runners::{Runner, RunnerSource};

/// Distro packages such as `proton-cachyos` and `proton-ge-custom-bin` install here.
const SYSTEM_COMPAT_TOOLS: &str = "/usr/share/steam/compatibilitytools.d";

/// Native Steam, its legacy symlinks, the Flatpak and the Snap, relative to `$HOME`.
const STEAM_ROOTS: [&str; 5] = [
    ".local/share/Steam",
    ".steam/steam",
    ".steam/root",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    "snap/steam/common/.local/share/Steam",
];

/// The library folders listed in a Steam root's `steamapps/libraryfolders.vdf`.
fn library_folders(vdf_path: &Path) -> io::Result<Vec<PathBuf>> {
    let text = fs::read_to_string(vdf_path)?;

    Ok(vdf_values(&text, "path")
        .into_iter()
        .map(PathBuf::from)
        .collect())
}

/// The value of each `"key" "value"` line naming `key`, at any depth of a text VDF.
pub(super) fn vdf_values(text: &str, key: &str) -> Vec<String> {
    let mut values = Vec::new();
    for line in text.lines() {
        if let [found, value, ..] = quoted_strings(line).as_slice()
            && found == key
        {
            values.push(value.clone());
        }
    }

    values
}

/// The quoted strings of one line, with VDF's `\\` and `\"` escapes undone.
fn quoted_strings(line: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut characters = line.chars();
    while characters.any(|character| character == '"') {
        let mut string = String::new();
        while let Some(character) = characters.next() {
            match character {
                '"' => break,
                '\\' => string.extend(characters.next()),
                _ => string.push(character),
            }
        }

        strings.push(string);
    }

    strings
}

/// Steam's Protons under one Steam root: each library's `Proton*` and `compatibilitytools.d`.
fn steam_runners(steam_root: &Path) -> Vec<Runner> {
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    let libraries = match library_folders(&vdf_path) {
        Ok(libraries) => libraries,
        Err(error) => {
            debug!("no Steam libraries from {}: {error}", vdf_path.display());
            vec![steam_root.to_path_buf()]
        }
    };

    let mut runners = Vec::new();
    for library in libraries {
        let common = library.join("steamapps").join("common");
        runners.extend(proton_folders(&common, |name| name.starts_with("Proton")));
    }

    runners.extend(proton_folders(
        &steam_root.join("compatibilitytools.d"),
        |_| true,
    ));

    runners
}

/// Steam's Protons for the current user, every Steam root counted once.
pub(super) fn steam_runners_for_user() -> Vec<Runner> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for root in STEAM_ROOTS {
            if let Ok(root) = dunce::canonicalize(home.join(root))
                && !roots.contains(&root)
            {
                roots.push(root);
            }
        }
    }

    let mut runners = Vec::new();
    for root in &roots {
        for runner in steam_runners(root) {
            if !runners.contains(&runner) {
                runners.push(runner);
            }
        }
    }

    runners.extend(proton_folders(Path::new(SYSTEM_COMPAT_TOOLS), |_| true));

    runners
}

fn proton_folders(dir: &Path, wanted: impl Fn(&str) -> bool) -> Vec<Runner> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut runners: Vec<Runner> = entries
        .flatten()
        .filter(|entry| wanted(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| Runner::proton_folder(entry.path(), RunnerSource::Steam))
        .collect();
    runners.sort_by(|left, right| left.name.cmp(&right.name));

    runners
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn proton(folder: &Path) {
        fs::create_dir_all(folder).expect("proton folder");
        fs::write(folder.join("proton"), "").expect("proton script");
    }

    fn vdf_string(path: &Path) -> String {
        path.display().to_string().replace('\\', r"\\")
    }

    #[test]
    fn library_folders_are_read_from_a_saved_vdf() {
        let folders = library_folders(&fixture("libraryfolders.vdf")).expect("parses");

        assert_eq!(
            folders,
            [
                PathBuf::from("/home/user/.local/share/Steam"),
                PathBuf::from("/mnt/games/SteamLibrary")
            ],
            "both libraries, in order"
        );
    }

    #[test]
    fn vdf_values_undo_escapes_and_skip_other_keys() {
        let text =
            "// comment\n\"a\"\n{\n\t\"path\"\t\t\"C:\\\\Steam \\\"x\\\"\"\n\t\"label\"\t\"\"\n}\n";

        assert_eq!(
            vdf_values(text, "path"),
            [r#"C:\Steam "x""#],
            "unescaped value"
        );
        assert!(vdf_values(text, "missing").is_empty(), "no such key");
    }

    #[test]
    fn steam_protons_are_found_in_every_library_and_compat_tools() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path().join("Steam");
        let library = temp.path().join("SteamLibrary");
        fs::create_dir_all(root.join("steamapps")).expect("steamapps");
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            vdf_string(&root),
            vdf_string(&library)
        );
        fs::write(root.join("steamapps/libraryfolders.vdf"), vdf).expect("vdf");

        proton(&root.join("steamapps/common/Proton - Experimental"));
        proton(&library.join("steamapps/common/Proton 9.0"));
        fs::create_dir_all(library.join("steamapps/common/Genshin")).expect("a game");
        fs::create_dir_all(library.join("steamapps/common/Proton 8.0")).expect("uninstalled");
        proton(&root.join("compatibilitytools.d/GE-Proton10-26"));

        let names: Vec<String> = steam_runners(&root)
            .into_iter()
            .map(|runner| runner.name)
            .collect();

        assert_eq!(
            names,
            ["Proton - Experimental", "Proton 9.0", "GE-Proton10-26"],
            "libraries in vdf order, then compatibilitytools.d"
        );
    }
}
