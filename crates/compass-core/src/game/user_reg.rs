//! Reading and editing single values in a Wine prefix's `user.reg` or `system.reg`.

use std::fmt::Write as _;
use std::ops::Range;

use super::settings::Value;

/// Wine wraps a binary value's line once it passes this many characters.
const WRAP_AFTER: usize = 76;

/// Does the file hold `key`, a path under `HKEY_CURRENT_USER` like `Software\miHoYo`?
pub(super) fn has_key(text: &str, key: &str) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();

    section(&lines, key).is_some()
}

pub(super) fn read_value(text: &str, key: &str, name: &str) -> Option<Value> {
    let lines: Vec<&str> = text.split('\n').collect();
    let entry = entry(&lines, section(&lines, key)?, name)?;

    parse(&lines[entry], name)
}

/// Reads a string value, undoing Wine's escaping.
///
/// Any other type is `None`.
#[cfg(any(not(windows), test))]
pub(crate) fn read_string(text: &str, key: &str, name: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let line = lines[entry(&lines, section(&lines, key)?, name)?.start];
    let quoted = line.get(format!("\"{name}\"=").len()..)?;

    unescape(quoted.strip_prefix('"')?.strip_suffix('"')?)
}

/// Replaces `name` under `key`, or adds it at the key's end; every other line stays as it was.
///
/// `None` when the file has no such key.
pub(super) fn set_value(text: &str, key: &str, name: &str, value: &Value) -> Option<String> {
    let written = encode(name, value);
    let mut lines: Vec<&str> = text.split('\n').collect();
    let section = section(&lines, key)?;
    let at = entry(&lines, section.clone(), name).unwrap_or(section.end..section.end);
    lines.splice(at, written.split('\n'));

    Some(lines.join("\n"))
}

/// The lines under `key`'s header, up to the blank line or header that ends them.
fn section(lines: &[&str], key: &str) -> Option<Range<usize>> {
    let header = format!("[{}]", escape(key));
    let start = lines.iter().position(|line| {
        line.get(..header.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(&header))
    })? + 1;
    let end = lines[start..]
        .iter()
        .position(|line| line.is_empty() || line.starts_with('['))
        .map_or(lines.len(), |length| start + length);

    Some(start..end)
}

/// The value's first line and the continuation lines after it.
fn entry(lines: &[&str], section: Range<usize>, name: &str) -> Option<Range<usize>> {
    let opening = format!("\"{name}\"=");
    // Wine matches names without case, and a later duplicate overwrites an earlier one.
    let start = section.start
        + lines[section.clone()].iter().rposition(|line| {
            line.get(..opening.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(&opening))
        })?;
    let mut end = start + 1;
    while end < section.end && lines[end - 1].ends_with('\\') {
        end += 1;
    }

    Some(start..end)
}

/// Reads a `hex:` or `dword:` value; any other type is `None`.
fn parse(lines: &[&str], name: &str) -> Option<Value> {
    let joined: String = lines
        .iter()
        .map(|line| line.trim_start().trim_end_matches('\\'))
        .collect();
    // `entry` already matched the name, in whatever case the file has it.
    let data = joined.get(format!("\"{name}\"=").len()..)?;

    if let Some(hex) = data.strip_prefix("hex:") {
        if hex.is_empty() {
            return Some(Value::Binary(Vec::new()));
        }

        return hex
            .split(',')
            .map(|byte| u8::from_str_radix(byte, 16).ok())
            .collect::<Option<Vec<_>>>()
            .map(Value::Binary);
    }

    let dword = data.strip_prefix("dword:")?;
    u32::from_str_radix(dword, 16).ok().map(Value::Dword)
}

/// The value's lines as Wine writes them.
fn encode(name: &str, value: &Value) -> String {
    let bytes = match value {
        Value::Dword(number) => return format!("\"{name}\"=dword:{number:08x}"),
        Value::Binary(bytes) => bytes,
    };

    let mut out = format!("\"{name}\"=hex:");
    let mut count = out.len();
    for (index, byte) in bytes.iter().enumerate() {
        let _ = write!(out, "{byte:02x}");
        count += 2;
        if index + 1 < bytes.len() {
            out.push(',');
            count += 1;
            if count > WRAP_AFTER {
                out.push_str("\\\n  ");
                count = 2;
            }
        }
    }

    out
}

/// Undoes `\\`, `\"` and Wine's one to four digit `\x` UTF-16 units.
#[cfg(any(not(windows), test))]
fn unescape(escaped: &str) -> Option<String> {
    let mut units = Vec::new();
    let mut chars = escaped.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            units.extend(c.encode_utf16(&mut [0; 2]).iter());
            continue;
        }

        match chars.next()? {
            'x' => {
                let mut unit = 0;
                for _ in 0..4 {
                    let Some(digit) = chars.peek().and_then(|c| c.to_digit(16)) else {
                        break;
                    };
                    unit = unit * 16 + digit;
                    chars.next();
                }

                units.push(u16::try_from(unit).ok()?);
            }
            other => units.extend(other.encode_utf16(&mut [0; 2]).iter()),
        }
    }

    String::from_utf16(&units).ok()
}

/// Escapes a key path the way Wine writes it in a header: `\x539f` for `原`.
fn escape(key: &str) -> String {
    let units: Vec<u16> = key.encode_utf16().collect();
    let mut out = String::new();
    for (index, &unit) in units.iter().enumerate() {
        match char::from_u32(u32::from(unit)) {
            Some(special @ ('\\' | '[' | ']')) => {
                out.push('\\');
                out.push(special);
            }
            Some(plain @ ' '..='~') => out.push(plain),
            // Wine pads to four digits only when a hex digit follows.
            _ if units.get(index + 1).is_some_and(|&next| {
                char::from_u32(u32::from(next)).is_some_and(|c| c.is_ascii_hexdigit())
            }) =>
            {
                let _ = write!(out, "\\x{unit:04x}");
            }
            _ => {
                let _ = write!(out, "\\x{unit:x}");
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/game/user.reg");
    const GENSHIN: &str = r"Software\miHoYo\Genshin Impact";
    const GENERAL_DATA: &str = "GENERAL_DATA_h2389025596";
    const HEIGHT: &str = "Screenmanager Resolution Height_h2627697771";
    const PROTOCOL: &str = "MIHOYOSDK_PROTOCOL_1_10_en_h3337479585";

    #[test]
    fn values_read_by_key_and_name() {
        assert!(has_key(FIXTURE, GENSHIN), "genshin key");
        assert!(
            has_key(FIXTURE, r"software\MIHOYO\genshin impact"),
            "any case"
        );
        assert!(!has_key(FIXTURE, r"Software\miHoYo"), "parent key");
        assert_eq!(
            read_value(FIXTURE, GENSHIN, HEIGHT),
            Some(Value::Dword(720))
        );
        assert_eq!(
            read_value(FIXTURE, GENSHIN, "FontSmoothing"),
            None,
            "other key"
        );

        let Some(Value::Binary(blob)) = read_value(FIXTURE, GENSHIN, GENERAL_DATA) else {
            panic!("the blob reads as binary");
        };
        assert!(blob.starts_with(b"{\"deviceUUID\""), "starts the JSON");
        assert_eq!(blob.last(), Some(&0), "ends with a NUL");
    }

    #[test]
    fn an_unchanged_blob_is_written_back_as_wine_wrote_it() {
        let blob = read_value(FIXTURE, GENSHIN, PROTOCOL).expect("blob");

        let written = set_value(FIXTURE, GENSHIN, PROTOCOL, &blob);

        let Value::Binary(bytes) = &blob else {
            panic!("binary: {blob:?}");
        };
        assert!(bytes.starts_with(b"{\"id\":0,\"app_id\":4,"), "decoded");
        assert_eq!(written.as_deref(), Some(FIXTURE), "same bytes");
    }

    #[test]
    fn a_string_reads_back_without_wine_escaping() {
        let text = "WINE REGISTRY Version 2\n\n[Software\\\\Open Shen] 1\n\"Path\"=\"Z:\\\\a \\\"b\\\"\\\\donn\\x00e9es\"\n\"Short\"=\"caf\\xe9\"\n\"Number\"=dword:00000001\n";

        assert_eq!(
            read_string(text, r"Software\Open Shen", "path").as_deref(),
            Some(r#"Z:\a "b"\données"#)
        );
        assert_eq!(
            read_string(text, r"Software\Open Shen", "Short").as_deref(),
            Some("café"),
            "two hex digits"
        );
        assert_eq!(
            read_string(text, r"Software\Open Shen", "Number"),
            None,
            "dword"
        );
        assert_eq!(
            read_string(text, r"Software\Open Shen", "Gone"),
            None,
            "missing"
        );
    }

    #[test]
    fn a_changed_dword_replaces_only_its_own_line() {
        let written = set_value(FIXTURE, GENSHIN, HEIGHT, &Value::Dword(1080)).expect("key");

        let expected = FIXTURE.replace(
            "\"Screenmanager Resolution Height_h2627697771\"=dword:000002d0",
            "\"Screenmanager Resolution Height_h2627697771\"=dword:00000438",
        );
        assert_ne!(expected, FIXTURE, "the fixture holds the old line");
        assert_eq!(written, expected);
    }

    #[test]
    fn names_match_without_case_and_the_last_duplicate_wins() {
        let text = "WINE REGISTRY Version 2\n\n[A] 1\n\"Name\"=dword:00000001\n\"NAME\"=dword:00000002\n\"Other\"=dword:00000003\n";

        let written = set_value(text, "A", "name", &Value::Dword(9)).expect("key");

        assert_eq!(read_value(text, "A", "name"), Some(Value::Dword(2)), "last");
        assert_eq!(
            written,
            "WINE REGISTRY Version 2\n\n[A] 1\n\"Name\"=dword:00000001\n\"name\"=dword:00000009\n\"Other\"=dword:00000003\n"
        );
    }

    #[test]
    fn a_missing_value_is_added_at_the_end_of_its_key() {
        let written = set_value(FIXTURE, GENSHIN, "New_h1", &Value::Dword(3)).expect("key");

        assert!(
            written.contains("\"UnitySelectMonitor_h17969598\"=dword:00000000\n\"New_h1\"=dword:00000003\n\n[Software\\\\Wine\\\\Drives]"),
            "{written}"
        );
        assert_eq!(
            read_value(&written, GENSHIN, "New_h1"),
            Some(Value::Dword(3))
        );
    }

    #[test]
    fn a_key_the_file_lacks_takes_no_value() {
        assert_eq!(
            set_value(FIXTURE, r"Software\miHoYo\原神", HEIGHT, &Value::Dword(1)),
            None
        );
    }

    #[test]
    fn a_long_binary_wraps_where_wine_wraps_it() {
        let text = "WINE REGISTRY Version 2\n\n[A] 1\n";
        let value = Value::Binary((0..60).collect());

        let written = set_value(text, "A", "B", &value).expect("key");

        let lines: Vec<_> = written.lines().skip(3).collect();
        assert_eq!(lines.len(), 3, "{written}");
        assert!(lines[0].starts_with("\"B\"=hex:00,01,"), "{written}");
        assert!(
            lines[0].ends_with("16,\\"),
            "23 bytes fit after the name: {written}"
        );
        assert!(lines[1].starts_with("  17,"), "{written}");
        assert_eq!(read_value(&written, "A", "B"), Some(value));
    }

    #[test]
    fn a_non_ascii_unit_pads_to_four_digits_only_before_a_hex_digit() {
        assert_eq!(escape("\u{e9}a"), r"\x00e9a", "hex digit next");
        assert_eq!(escape("\u{e9}z"), r"\xe9z", "other letter next");
        assert_eq!(escape("\u{e9}"), r"\xe9", "last");
    }

    #[test]
    fn a_non_ascii_key_matches_its_escaped_header() {
        let text = "WINE REGISTRY Version 2\n\n[Software\\\\miHoYo\\\\\\x539f\\x795e] 1\n\"A\"=dword:00000002\n";

        assert_eq!(
            read_value(text, r"Software\miHoYo\原神", "A"),
            Some(Value::Dword(2))
        );
    }
}
