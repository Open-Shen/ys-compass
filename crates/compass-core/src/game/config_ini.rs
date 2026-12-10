//! Line-level edits to the game's `config.ini` that leave every other byte alone.

const SECTION: &str = "General";

/// The value of `key` in the `[General]` section.
pub(super) fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_general = false;
    for line in text.lines().map(bare) {
        if let Some(section) = section_name(line) {
            in_general = section.eq_ignore_ascii_case(SECTION);
        } else if in_general
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim());
        }
    }

    None
}

/// `text` with `key` set in `[General]`, adding the key or the section when missing.
pub(super) fn with_value(text: &str, key: &str, value: &str) -> String {
    let newline = if text.is_empty() || text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let entry = format!("{key}={value}");
    let replacing = self::value(text, key).is_some();

    let mut out = String::with_capacity(text.len() + entry.len() + 2);
    let mut in_general = false;
    let mut written = false;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let ending = &line[content.len()..];
        let trimmed = bare(content);

        if let Some(section) = section_name(trimmed) {
            in_general = section.eq_ignore_ascii_case(SECTION);
            out.push_str(line);
            if in_general && !replacing && !written {
                if ending.is_empty() {
                    out.push_str(newline);
                }
                out.push_str(&entry);
                out.push_str(newline);
                written = true;
            }
        } else if in_general && replacing && !written && key_of(trimmed) == Some(key) {
            out.push_str(&entry);
            out.push_str(ending);
            written = true;
        } else {
            out.push_str(line);
        }
    }

    if !written {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.extend(["[", SECTION, "]", newline, &entry, newline]);
    }

    out
}

fn bare(line: &str) -> &str {
    line.trim_start_matches('\u{feff}').trim()
}

fn section_name(line: &str) -> Option<&str> {
    line.strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

fn key_of(line: &str) -> Option<&str> {
    line.split_once('=').map(|(name, _)| name.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real file: a BOM, `CRLF` and a trailing blank line.
    const HOYOPLAY: &str = "\u{feff}[General]\r\nchannel=1\r\ncps=hoyoverse\r\ngame_version=7.2.0\r\nsub_channel=0\r\nwpf_version=7.2.0.49085326\r\n\r\n";

    #[test]
    fn reads_keys_from_the_general_section_past_the_bom() {
        assert_eq!(value(HOYOPLAY, "game_version"), Some("7.2.0"), "version");
        assert_eq!(value(HOYOPLAY, "cps"), Some("hoyoverse"), "cps");
        assert_eq!(value(HOYOPLAY, "missing"), None, "absent key");
    }

    #[test]
    fn rewriting_the_version_changes_only_that_value() {
        let written = with_value(HOYOPLAY, "game_version", "7.3.0");
        assert_eq!(
            written,
            HOYOPLAY.replace("game_version=7.2.0", "game_version=7.3.0"),
            "diff"
        );
        assert_eq!(value(&written, "game_version"), Some("7.3.0"), "read back");
    }

    #[test]
    fn a_missing_key_is_added_to_the_general_section() {
        let text = "[General]\nchannel=14\n\n[Other]\ngame_version=1.0.0\n";
        let written = with_value(text, "game_version", "7.2.0");
        assert_eq!(value(&written, "game_version"), Some("7.2.0"), "read back");
        assert!(
            written.ends_with("[Other]\ngame_version=1.0.0\n"),
            "other section kept"
        );
        assert!(written.contains("channel=14\n"), "other keys kept");
    }

    #[test]
    fn an_empty_file_gains_the_section_with_crlf() {
        assert_eq!(
            with_value("", "game_version", "7.2.0"),
            "[General]\r\ngame_version=7.2.0\r\n"
        );
    }

    #[test]
    fn a_general_section_at_the_end_without_a_newline_gains_the_key() {
        assert_eq!(
            with_value("channel=1\n[General]", "game_version", "7.2.0"),
            "channel=1\n[General]\ngame_version=7.2.0\n"
        );
    }

    #[test]
    fn a_file_without_a_general_section_gains_one_at_the_end() {
        assert_eq!(
            with_value("[Other]\nkey=1", "game_version", "7.2.0"),
            "[Other]\nkey=1\n[General]\ngame_version=7.2.0\n"
        );
    }

    #[test]
    fn keys_in_other_sections_are_not_read() {
        assert_eq!(
            value("[Other]\ngame_version=1.0.0\n", "game_version"),
            None,
            "wrong section"
        );
    }
}
