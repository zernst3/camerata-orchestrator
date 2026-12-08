//! The reader of `git diff --raw -z -M --no-abbrev` text: each file's old and new blob ids.
//!
//! The diff map uses it to know which blocks of the diff must show changed lines. A block whose
//! content changed (its blob ids differ, or an added or removed file that is not empty) must have
//! hunks or a "Binary files" line; one whose content did not change (a pure rename, a mode-only
//! change, a binary file moved) must have neither. Text cut before a block's `index` line, which
//! would read as a pure rename or a mode change only, is caught exactly, binary files included,
//! and so is a block of a type change cut away whole.
//!
//! A record is `:OLDMODE NEWMODE OLDID NEWID STATUS\0PATH\0`, or with a second path for a rename
//! (`R` and a score). Names are never quoted.

use super::DiffMapError;

/// The id of an empty file in SHA-1 and SHA-256 repositories (`git hash-object --stdin </dev/null`).
const EMPTY_BLOBS: [&str; 2] = [
    "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391",
    "473a0f4c3be8a93681a267e3b1e9a7dcda1185436fe141f7749120a303721813",
];

/// One block the diff must hold: its old and new path (as text) and whether it shows changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Expected {
    pub(super) old_path: Option<String>,
    pub(super) new_path: Option<String>,
    pub(super) changed: bool,
}

fn bad(why: &str) -> DiffMapError {
    DiffMapError::NameList {
        why: format!("the blob list {why}"),
    }
}

/// The next NUL-separated field as a path, read lossily as the rest of the map reads names.
fn path<'a>(parts: &mut impl Iterator<Item = &'a [u8]>) -> Result<String, DiffMapError> {
    match parts.next() {
        Some(p) if !p.is_empty() => Ok(String::from_utf8_lossy(p).into_owned()),
        _ => Err(bad("ends before a record's path")),
    }
}

fn is_id(field: &str) -> bool {
    matches!(field.len(), 40 | 64) && field.bytes().all(|b| b.is_ascii_hexdigit())
}

fn not_empty(id: &str) -> bool {
    !EMPTY_BLOBS.contains(&id)
}

/// Every block the raw records call for, in order.
pub(super) fn expected_blocks(text: &[u8]) -> Result<Vec<Expected>, DiffMapError> {
    let mut out = Vec::new();
    if text.is_empty() {
        return Ok(out);
    }
    let Some(body) = text.strip_suffix(b"\0") else {
        return Err(bad("ends in the middle of a record"));
    };
    let mut parts = body.split(|b| *b == 0);
    while let Some(record) = parts.next() {
        let record =
            std::str::from_utf8(record).map_err(|_| bad("holds a record that is not text"))?;
        let fields: Vec<&str> = record
            .strip_prefix(':')
            .ok_or_else(|| bad("holds a record that does not start with a colon"))?
            .split(' ')
            .collect();
        let [_old_mode, _new_mode, old_id, new_id, status] = fields[..] else {
            return Err(bad("holds a record without five fields"));
        };
        if !is_id(old_id) || !is_id(new_id) {
            return Err(bad("holds an id that is not a full object id"));
        }
        let differs = old_id != new_id;
        match status.as_bytes().first() {
            Some(b'M') if status.len() == 1 => {
                let p = path(&mut parts)?;
                out.push(Expected {
                    old_path: Some(p.clone()),
                    new_path: Some(p),
                    changed: differs,
                });
            }
            Some(b'R') if status[1..].bytes().all(|b| b.is_ascii_digit()) => {
                let old = path(&mut parts)?;
                let new = path(&mut parts)?;
                out.push(Expected {
                    old_path: Some(old),
                    new_path: Some(new),
                    changed: differs,
                });
            }
            Some(b'A') if status.len() == 1 => out.push(Expected {
                old_path: None,
                new_path: Some(path(&mut parts)?),
                changed: not_empty(new_id),
            }),
            Some(b'D') if status.len() == 1 => out.push(Expected {
                old_path: Some(path(&mut parts)?),
                new_path: None,
                changed: not_empty(old_id),
            }),
            // A type change: git prints the old file's removal and the new file's addition.
            Some(b'T') if status.len() == 1 => {
                let p = path(&mut parts)?;
                out.push(Expected {
                    old_path: Some(p.clone()),
                    new_path: None,
                    changed: not_empty(old_id),
                });
                out.push(Expected {
                    old_path: None,
                    new_path: Some(p),
                    changed: not_empty(new_id),
                });
            }
            _ => {
                return Err(DiffMapError::Unsupported {
                    why: format!("the blob list has a change of kind {status:?}"),
                })
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "1111111111111111111111111111111111111111";
    const B: &str = "2222222222222222222222222222222222222222";
    const Z: &str = "0000000000000000000000000000000000000000";
    const E: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";

    fn expected(old: Option<&str>, new: Option<&str>, changed: bool) -> Expected {
        Expected {
            old_path: old.map(str::to_string),
            new_path: new.map(str::to_string),
            changed,
        }
    }

    #[test]
    fn each_kind_of_record_names_its_blocks() {
        let text = format!(
            ":100644 100644 {A} {B} M\0a.txt\0:100644 100755 {A} {A} M\0run.sh\0\
:100644 100644 {A} {A} R100\0b in.bin\0b out.bin\0:100644 100644 {A} {B} R090\0o\0n\0\
:000000 100644 {Z} {E} A\0empty\0:000000 100644 {Z} {B} A\0new\0\
:100644 000000 {E} {Z} D\0was empty\0:100644 000000 {A} {Z} D\0gone\0\
:120000 100644 {A} {B} T\0link\0"
        );
        let got = expected_blocks(text.as_bytes()).unwrap();
        assert_eq!(
            got,
            vec![
                expected(Some("a.txt"), Some("a.txt"), true),
                expected(Some("run.sh"), Some("run.sh"), false),
                expected(Some("b in.bin"), Some("b out.bin"), false),
                expected(Some("o"), Some("n"), true),
                expected(None, Some("empty"), false),
                expected(None, Some("new"), true),
                expected(Some("was empty"), None, false),
                expected(Some("gone"), None, true),
                expected(Some("link"), None, true),
                expected(None, Some("link"), true),
            ]
        );
        assert_eq!(expected_blocks(b"").unwrap(), Vec::new());
    }

    #[test]
    fn cut_or_malformed_records_are_errors() {
        let ok = format!(":100644 100644 {A} {B} M\0a.txt\0");
        for bad in [
            ok.trim_end_matches('\0').to_string(),
            format!(":100644 100644 {A} {B} M\0"),
            format!(":100644 100644 {A} {B} R090\0old\0"),
            format!(":100644 100644 {A} {B} R090\0old\0\0"),
            format!("100644 100644 {A} {B} M\0a\0"),
            format!(":100644 100644 {A} M\0a\0"),
            format!(":100644 100644 1111111 {B} M\0a\0"),
            format!(":100644 100644 {A} {B} C100\0a\0b\0"),
            format!(":100644 100644 {A} {B} U\0a\0"),
            format!(":100644 100644 {A} {B} Rx\0a\0b\0"),
            format!(":100644 100644 {A} {B} MM\0a\0"),
            format!(":000000 100644 {Z} {B} A1\0a\0"),
            format!(":100644 000000 {A} {Z} D1\0a\0"),
            format!(":120000 100644 {A} {B} T1\0a\0"),
        ] {
            assert!(expected_blocks(bad.as_bytes()).is_err(), "{bad:?}");
        }
    }
}
