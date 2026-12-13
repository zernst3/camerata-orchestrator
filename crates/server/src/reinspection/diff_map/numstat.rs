//! The reader of `git diff --numstat -z -M` text: how many lines each file gained and lost.
//!
//! The diff map checks the hunks it read against these counts, file by file. Text cut short can
//! only lose its end, and the end of the last file's block can be lost at a line break that leaves
//! a well formed block: cut before its `index` line, a rename with edits reads as a pure rename
//! and a mode change with edits as a mode change only, with every line kept. The path list cannot
//! see that (the path is still there); the counts can.
//!
//! A record is `ADDED\tREMOVED\tPATH\0`, or `ADDED\tREMOVED\t\0OLD\0NEW\0` for a rename; a binary
//! file has `-` for both counts. Names are never quoted. A type change (a link that became a
//! file) is one record for the path, while the diff prints it as a removal and an addition.

use std::collections::BTreeMap;

use super::parse::MAX_LINE;
use super::DiffMapError;

/// What one path's records say changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Counts {
    Lines { added: usize, removed: usize },
    Binary,
}

impl Counts {
    /// Two records (or blocks) for one path, together. Binary wins: its lines are not counted.
    pub(super) fn plus(self, other: Counts) -> Counts {
        match (self, other) {
            (
                Counts::Lines { added, removed },
                Counts::Lines {
                    added: a,
                    removed: r,
                },
            ) => Counts::Lines {
                added: added.saturating_add(a),
                removed: removed.saturating_add(r),
            },
            _ => Counts::Binary,
        }
    }
}

fn bad(why: &str) -> DiffMapError {
    DiffMapError::NameList {
        why: format!("the line counts {why}"),
    }
}

/// Every path's counts, keyed by its path in the later commit (its only path when it was
/// removed), names read lossily as the rest of the map reads them.
pub(super) fn parse_numstat_z(text: &[u8]) -> Result<BTreeMap<String, Counts>, DiffMapError> {
    let mut out = BTreeMap::new();
    if text.is_empty() {
        return Ok(out);
    }
    let Some(body) = text.strip_suffix(b"\0") else {
        return Err(bad("end in the middle of a record"));
    };
    let mut parts = body.split(|b| *b == 0);
    while let Some(record) = parts.next() {
        let mut fields = record.splitn(3, |b| *b == b'\t');
        let (Some(added), Some(removed), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            return Err(bad("hold a record without two counts and a path"));
        };
        let counts = match (added, removed) {
            (b"-", b"-") => Counts::Binary,
            _ => Counts::Lines {
                added: count(added)?,
                removed: count(removed)?,
            },
        };
        let key = if path.is_empty() {
            // A rename: the old and the new path follow as their own fields.
            let (Some(_old), Some(new)) = (parts.next(), parts.next()) else {
                return Err(bad("end inside a rename"));
            };
            new
        } else {
            path
        };
        if key.is_empty() {
            return Err(bad("name an empty path"));
        }
        let key = String::from_utf8_lossy(key).into_owned();
        let merged = match out.get(&key) {
            Some(before) => counts.plus(*before),
            None => counts,
        };
        out.insert(key, merged);
    }
    Ok(out)
}

fn count(field: &[u8]) -> Result<usize, DiffMapError> {
    if field.is_empty() || !field.iter().all(u8::is_ascii_digit) {
        return Err(bad("hold a count that is not a number"));
    }
    std::str::from_utf8(field)
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| *n <= MAX_LINE)
        .ok_or_else(|| bad("hold a count that is too large"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(added: usize, removed: usize) -> Counts {
        Counts::Lines { added, removed }
    }

    #[test]
    fn records_renames_binaries_and_odd_names_are_read() {
        let text = b"10\t0\ta.txt\0-\t-\tb.bin\x001\t1\tcaf\xc3\xa9 \"q\".txt\0\
1\t1\t\0ren.txt\0re named.txt\x000\t0\tx\xff\0";
        let m = parse_numstat_z(text).unwrap();
        assert_eq!(m.get("a.txt"), Some(&lines(10, 0)));
        assert_eq!(m.get("b.bin"), Some(&Counts::Binary));
        assert_eq!(m.get("caf\u{e9} \"q\".txt"), Some(&lines(1, 1)));
        assert_eq!(m.get("re named.txt"), Some(&lines(1, 1)));
        assert_eq!(m.get("ren.txt"), None);
        assert_eq!(m.get("x\u{fffd}"), Some(&lines(0, 0)));
        assert_eq!(parse_numstat_z(b"").unwrap(), BTreeMap::new());
    }

    #[test]
    fn two_records_for_one_path_add_up() {
        let m = parse_numstat_z(b"1\t0\tlink\x000\t1\tlink\0").unwrap();
        assert_eq!(m.get("link"), Some(&lines(1, 1)));
        let m = parse_numstat_z(b"1\t0\tx\0-\t-\tx\0").unwrap();
        assert_eq!(m.get("x"), Some(&Counts::Binary));
    }

    #[test]
    fn cut_or_malformed_records_are_errors() {
        for bad in [
            &b"10\t0\ta.txt"[..],
            b"10\t0\0",
            b"10\ta.txt\0",
            b"x\t0\ta.txt\0",
            b"\t0\ta.txt\0",
            b"-\t0\ta.txt\0",
            b"1\t1\t\0old\0",
            b"1\t1\t\0old\0\0",
            b"99999999999999999999\t0\ta\0",
            b"4294967296\t0\ta\0",
        ] {
            assert!(
                parse_numstat_z(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }
}
