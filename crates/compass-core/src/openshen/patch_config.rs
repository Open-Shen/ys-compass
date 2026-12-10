//! The client patch's `config.toml` beside the game executable.

use std::path::Path;
use std::{fs, io};

use toml_edit::{Array, DocumentMut, Item, Value};

/// The GM panel's `chainload` entry, relative to the game folder.
pub const GM_OVERLAY: &str = "mods/gm_overlay.dll";

#[derive(Debug, thiserror::Error)]
pub enum PatchConfigError {
    #[error("config.toml: {0}")]
    Parse(#[from] toml_edit::TomlError),
    #[error("config.toml: `chainload` is not a list of paths")]
    NotAList,
    #[error("config.toml: {0}")]
    Io(#[from] io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Add,
    Remove,
}

/// Adds `entry` to `chainload` or removes it, leaving the rest of the text as it was.
pub fn set_chainload(text: &str, entry: &str, change: Change) -> Result<String, PatchConfigError> {
    let mut document: DocumentMut = text.parse()?;
    let item = match change {
        Change::Add => document
            .entry("chainload")
            .or_insert_with(|| Item::Value(Value::Array(Array::new()))),
        Change::Remove => match document.get_mut("chainload") {
            Some(item) => item,
            None => return Ok(text.to_owned()),
        },
    };
    let list = item.as_array_mut().ok_or(PatchConfigError::NotAList)?;

    let listed = list
        .iter()
        .any(|value| value.as_str().is_some_and(|path| same_path(path, entry)));
    if change == Change::Add && !listed {
        list.push(entry);
    }
    if change == Change::Remove {
        list.retain(|value| !value.as_str().is_some_and(|path| same_path(path, entry)));
    }

    Ok(document.to_string())
}

/// Runs `set_chainload` on the file.
pub fn set_chainload_in_file(
    path: &Path,
    entry: &str,
    change: Change,
) -> Result<(), PatchConfigError> {
    let text = read_or_empty(path)?;
    let edited = set_chainload(&text, entry, change)?;
    if edited != text {
        fs::write(path, edited)?;
    }

    Ok(())
}

/// The `entries` the file's `chainload` doesn't list yet.
pub fn unlisted_chainload(
    path: &Path,
    entries: &[String],
) -> Result<Vec<String>, PatchConfigError> {
    let mut text = read_or_empty(path)?;
    let mut unlisted = Vec::new();
    for entry in entries {
        let edited = set_chainload(&text, entry, Change::Add)?;
        if edited != text {
            unlisted.push(entry.clone());
            text = edited;
        }
    }

    Ok(unlisted)
}

/// A missing file reads as empty, since every key is optional.
fn read_or_empty(path: &Path) -> Result<String, PatchConfigError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

/// The patch runs on Windows, so case and slash direction don't tell two paths apart.
fn same_path(left: &str, right: &str) -> bool {
    left.replace('\\', "/")
        .eq_ignore_ascii_case(&right.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"# Copy beside the game executable as config.toml.
address = "192.168.1.20"   # the host
port = 8080
# DLLs loaded in order once the patch is in.
chainload = ["mods/other.dll"]
"#;

    #[test]
    fn enabling_appends_the_entry_and_keeps_comments_and_other_keys() {
        let edited = set_chainload(EXAMPLE, GM_OVERLAY, Change::Add).expect("valid config");
        assert_eq!(
            edited,
            EXAMPLE.replace(
                r#"["mods/other.dll"]"#,
                r#"["mods/other.dll", "mods/gm_overlay.dll"]"#
            )
        );
    }

    #[test]
    fn enabling_twice_or_with_a_backslash_spelling_adds_nothing() {
        let once = set_chainload(EXAMPLE, GM_OVERLAY, Change::Add).expect("valid config");
        assert_eq!(
            set_chainload(&once, GM_OVERLAY, Change::Add).expect("valid config"),
            once
        );

        let windows = "chainload = ['Mods\\gm_overlay.dll']\n";
        assert_eq!(
            set_chainload(windows, GM_OVERLAY, Change::Add).expect("valid config"),
            windows
        );
    }

    #[test]
    fn disabling_removes_only_the_entry() {
        let enabled = set_chainload(EXAMPLE, GM_OVERLAY, Change::Add).expect("valid config");
        let disabled = set_chainload(&enabled, GM_OVERLAY, Change::Remove).expect("valid config");
        assert!(
            disabled.contains(r#"chainload = ["mods/other.dll"]"#),
            "{disabled}"
        );
        assert!(
            disabled.contains("address = \"192.168.1.20\"   # the host"),
            "{disabled}"
        );
        assert_eq!(
            set_chainload(EXAMPLE, GM_OVERLAY, Change::Remove).expect("valid config"),
            EXAMPLE
        );
    }

    #[test]
    fn a_config_without_chainload_gets_one() {
        let edited = set_chainload("port = 8080\n", GM_OVERLAY, Change::Add).expect("valid config");
        assert_eq!(
            edited,
            "port = 8080\nchainload = [\"mods/gm_overlay.dll\"]\n"
        );
    }

    #[test]
    fn removing_from_a_config_without_chainload_changes_nothing() {
        let text = "port = 8080\n";
        assert_eq!(
            set_chainload(text, GM_OVERLAY, Change::Remove).expect("valid config"),
            text
        );
    }

    #[test]
    fn removing_from_a_missing_file_creates_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        set_chainload_in_file(&path, GM_OVERLAY, Change::Remove).expect("no-op");
        assert!(!path.exists(), "file created");
    }

    #[test]
    fn a_chainload_that_is_not_a_list_is_an_error() {
        let result = set_chainload("chainload = \"x.dll\"\n", GM_OVERLAY, Change::Add);
        assert!(
            matches!(result, Err(PatchConfigError::NotAList)),
            "{result:?}"
        );
    }

    #[test]
    fn a_missing_file_is_created_with_the_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        set_chainload_in_file(&path, GM_OVERLAY, Change::Add).expect("written");
        let text = fs::read_to_string(&path).expect("readable");
        assert_eq!(text, "chainload = [\"mods/gm_overlay.dll\"]\n");
    }
}
