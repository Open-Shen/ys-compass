//! Which running processes are an install's game.

use std::fs;
use std::path::{Path, PathBuf};

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::Install;

impl Install {
    /// Is the game from this folder running? Another install's game doesn't count.
    pub fn is_running(&self) -> bool {
        let mut system = System::new();
        let read = ProcessRefreshKind::new()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet);
        system.refresh_processes_specifics(ProcessesToUpdate::All, read);

        let executable = self.region().executable();
        system.processes().values().any(|process| {
            let arg0 = process.cmd().first().map(|arg| arg.to_string_lossy());
            let name = process.name().to_string_lossy();
            belongs(
                &name,
                process.exe(),
                arg0.as_deref(),
                executable,
                self.folder(),
            )
        })
    }
}

/// Does a process with this name, executable path and first argument run `executable` from `folder`?
///
/// A process whose path and arguments can't be read (an elevated game) counts by name alone.
fn belongs(
    name: &str,
    exe: Option<&Path>,
    arg0: Option<&str>,
    executable: &str,
    folder: &Path,
) -> bool {
    let named_by_arg = arg0
        .and_then(|arg| arg.rsplit(['/', '\\']).next())
        .is_some_and(|file| file.eq_ignore_ascii_case(executable));
    if !ends_with_ignoring_case(name, executable) && !named_by_arg {
        return false;
    }

    if exe.is_none() && arg0.is_none() {
        return true;
    }

    let host_arg0 = arg0.map(host_path);
    exe.into_iter()
        .chain(host_arg0.as_deref())
        .any(|path| inside(path, folder))
        || arg0.is_some_and(|arg| on_wine_drive(arg, folder))
}

/// Does a Wine path on a drive other than Z: end in `folder`'s last names?
///
/// That drive maps into a prefix this check doesn't know, so only the tail can be compared.
#[cfg(not(windows))]
fn on_wine_drive(arg: &str, folder: &Path) -> bool {
    use std::path::Component;

    let mut chars = arg.chars();
    let (Some(drive), Some(':')) = (chars.next(), chars.next()) else {
        return false;
    };
    if !drive.is_ascii_alphabetic() || drive.eq_ignore_ascii_case(&'z') {
        return false;
    }

    let mut names: Vec<&str> = chars
        .as_str()
        .split(['/', '\\'])
        .filter(|name| !name.is_empty())
        .collect();
    names.pop();
    let folder_names: Vec<String> = folder
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();

    names.len() <= folder_names.len()
        && names
            .iter()
            .rev()
            .zip(folder_names.iter().rev())
            .all(|(name, folder_name)| name.eq_ignore_ascii_case(folder_name))
}

/// Windows paths are the host's own, so `inside` already compares them.
#[cfg(windows)]
fn on_wine_drive(_arg: &str, _folder: &Path) -> bool {
    false
}

/// Is a `wineserver` of this user serving `pfx`? It rewrites `user.reg` from memory when it saves.
#[cfg(not(windows))]
pub(super) fn wineserver_running(pfx: &Path) -> bool {
    let Ok(processes) = fs::read_dir("/proc") else {
        return false;
    };

    processes.flatten().any(|process| {
        let process = process.path();
        let name = fs::read_to_string(process.join("comm")).unwrap_or_default();
        // Another user's environ can't be read, so their wineservers never count.
        name.starts_with("wineserver")
            && fs::read(process.join("environ")).is_ok_and(|environ| serves_prefix(&environ, pfx))
    })
}

/// Does a `/proc/<pid>/environ` buffer set `WINEPREFIX` to `pfx`?
#[cfg(not(windows))]
fn serves_prefix(environ: &[u8], pfx: &Path) -> bool {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    environ
        .split(|&byte| byte == 0)
        .filter_map(|variable| variable.strip_prefix(b"WINEPREFIX="))
        .any(|value| Path::new(OsStr::from_bytes(value)) == pfx)
}

fn ends_with_ignoring_case(text: &str, suffix: &str) -> bool {
    text.len() >= suffix.len()
        && text
            .get(text.len() - suffix.len()..)
            .is_some_and(|end| end.eq_ignore_ascii_case(suffix))
}

/// Resolves the path's folder, so a link inside the folder can't move the file elsewhere.
fn inside(path: &Path, folder: &Path) -> bool {
    let resolved = match (path.parent().map(fs::canonicalize), path.file_name()) {
        (Some(Ok(parent)), Some(file)) => parent.join(file),
        _ => path.to_path_buf(),
    };

    #[cfg(windows)]
    {
        let lower = |path: &Path| {
            super::launch::without_verbatim_prefix(path)
                .to_string_lossy()
                .to_lowercase()
        };
        Path::new(&lower(&resolved)).starts_with(lower(folder))
    }

    #[cfg(not(windows))]
    resolved.starts_with(folder)
}

/// Turns a Wine path like `z:\games\GenshinImpact.exe` into the Unix path it names.
fn host_path(arg: &str) -> PathBuf {
    #[cfg(not(windows))]
    if let Some(rest) = arg.strip_prefix("z:").or_else(|| arg.strip_prefix("Z:")) {
        return PathBuf::from(rest.replace('\\', "/"));
    }

    PathBuf::from(arg)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "GenshinImpact.exe";

    #[cfg(not(windows))]
    #[test]
    fn a_native_process_counts_only_for_the_folder_it_runs_from() {
        let exe = Path::new("/games/a/GenshinImpact.exe");
        assert!(
            belongs(EXE, Some(exe), None, EXE, Path::new("/games/a")),
            "own"
        );
        assert!(
            !belongs(EXE, Some(exe), None, EXE, Path::new("/games/b")),
            "other"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_wine_process_counts_by_its_drive_z_path() {
        let preloader = Path::new("/usr/lib/wine/wine64-preloader");
        // Linux cuts the process name to 15 bytes; Proton passes a mixed path.
        for arg0 in [
            r"z:\/games/a/GenshinImpact.exe",
            r"Z:\games\a\GenshinImpact.exe",
        ] {
            let own = belongs(
                "GenshinImpact.e",
                Some(preloader),
                Some(arg0),
                EXE,
                Path::new("/games/a"),
            );
            let other = belongs(
                "GenshinImpact.e",
                Some(preloader),
                Some(arg0),
                EXE,
                Path::new("/games/b"),
            );
            assert!(own, "own: {arg0}");
            assert!(!other, "other: {arg0}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn a_wine_process_on_a_prefix_drive_counts_by_the_folders_tail() {
        let preloader = Path::new("/usr/lib/wine/wine64-preloader");
        let arg0 = r"C:\Program Files\HoYoPlay\games\Genshin Impact game\GenshinImpact.exe";
        let in_prefix = Path::new("/pfx/drive_c/Program Files/HoYoPlay/games/Genshin Impact game");
        let elsewhere = Path::new("/games/Genshin Impact game");
        let belongs_to =
            |folder| belongs("GenshinImpact.e", Some(preloader), Some(arg0), EXE, folder);

        assert!(belongs_to(in_prefix), "own");
        assert!(!belongs_to(elsewhere), "other");
        assert!(
            !belongs(
                "GenshinImpact.e",
                Some(preloader),
                Some(r"z:\x\games\a\GenshinImpact.exe"),
                EXE,
                Path::new("/other/games/a"),
            ),
            "Z: compares whole paths"
        );
    }

    #[test]
    fn another_executable_never_counts() {
        let exe = Path::new("/games/a/YuanShen.exe");
        assert!(!belongs(
            "YuanShen.exe",
            Some(exe),
            None,
            EXE,
            Path::new("/games/a")
        ));
    }

    #[test]
    fn an_unreadable_process_counts_by_name() {
        assert!(
            belongs(EXE, None, None, EXE, Path::new("/games/a")),
            "same name"
        );
        assert!(
            !belongs("notepad.exe", None, None, EXE, Path::new("/games/a")),
            "other"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_wineserver_counts_only_for_its_own_prefix() {
        let environ = b"HOME=/home/a\0WINEPREFIX=/data/prefixes/main/pfx/\0LANG=C\0";
        let pfx = Path::new("/data/prefixes/main/pfx");

        assert!(serves_prefix(environ, pfx), "own");
        assert!(
            !serves_prefix(environ, Path::new("/data/prefixes/other/pfx")),
            "other"
        );
        assert!(
            !serves_prefix(
                b"HOME=/home/a\0OLD_WINEPREFIX=/data/prefixes/main/pfx\0",
                pfx
            ),
            "another variable"
        );
        assert!(!serves_prefix(b"", pfx), "unreadable");
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_compare_without_case_or_the_verbatim_prefix() {
        let exe = Path::new(r"C:\Games\A\GenshinImpact.exe");
        assert!(
            belongs(EXE, Some(exe), None, EXE, Path::new(r"\\?\C:\games\a")),
            "own"
        );
        assert!(
            !belongs(EXE, Some(exe), None, EXE, Path::new(r"\\?\C:\games\b")),
            "other"
        );
    }
}
