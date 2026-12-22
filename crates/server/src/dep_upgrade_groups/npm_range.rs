//! Whether an npm version range admits a version, read offline (#827).
//!
//! A via-dependency Fix says "update the lockfile" only when every version range on the way from
//! the parent to the vulnerable package already allows the fixed version. This module answers that
//! for one range, with the range grammar npm and classic Yarn write in a lockfile: `||` sets of
//! comparators, hyphen ranges, x-ranges (`1.x`, `1.2.*`, `*`), and the `^`, `~` (and `~>`), `=`,
//! `<`, `<=`, `>` and `>=` operators, with their partial-version rules.
//!
//! Fail closed: anything it does not read (a dist-tag such as `latest`, an `npm:` alias, a git,
//! file, link or URL source, a prerelease in the range or in the version, a bound whose next major,
//! minor or patch would pass the largest number a part holds) is `None`, "not known", and the
//! caller then claims nothing about a lockfile refresh.

/// A full version, `major.minor.patch`.
type Version = (u64, u64, u64);

/// One bound a version must meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    Ge(Version),
    Gt(Version),
    Le(Version),
    Lt(Version),
    Eq(Version),
    /// No version meets it (`>*`, `<*`).
    Never,
}

impl Bound {
    fn admits(self, v: Version) -> bool {
        match self {
            Bound::Ge(b) => v >= b,
            Bound::Gt(b) => v > b,
            Bound::Le(b) => v <= b,
            Bound::Lt(b) => v < b,
            Bound::Eq(b) => v == b,
            Bound::Never => false,
        }
    }
}

/// A partial version: each part `None` when it is a wildcard (`x`, `X`, `*`) or left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Partial {
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
}

/// `Some(true)` when `range` admits `version`, `Some(false)` when it does not, and `None` when
/// either is not read here (see the module comment).
pub(crate) fn allows(range: &str, version: &str) -> Option<bool> {
    let v = full_version(version)?;
    let mut any = false;
    for set in range.split("||") {
        let bounds = comparator_set(set)?;
        if bounds.iter().all(|b| b.admits(v)) {
            any = true;
        }
    }
    Some(any)
}

/// Which side of `since` every version `range` admits is on: `Some(true)` when each is at or after
/// it, `Some(false)` when each is before it, and `None` when the range admits both, admits
/// nothing or is not read here (#1639). Fail closed like [`allows`]: a bound that does not prove
/// a side proves nothing.
pub(crate) fn all_at_or_after(range: &str, since: Version) -> Option<bool> {
    let mut side: Option<bool> = None;
    for set in range.split("||") {
        let bounds = comparator_set(set)?;
        if bounds.contains(&Bound::Never) {
            continue;
        }
        let after = bounds.iter().any(|b| match *b {
            Bound::Ge(v) | Bound::Gt(v) | Bound::Eq(v) => v >= since,
            _ => false,
        });
        let before = bounds.iter().any(|b| match *b {
            Bound::Lt(v) => v <= since,
            Bound::Le(v) | Bound::Eq(v) => v < since,
            _ => false,
        });
        let this = match (after, before) {
            (true, false) => true,
            (false, true) => false,
            _ => return None,
        };
        if side.is_some_and(|s| s != this) {
            return None;
        }
        side = Some(this);
    }
    side
}

/// A version with all three parts and no prerelease. A build suffix (`+abc`) is ignored, as
/// semver orders versions without it.
fn full_version(s: &str) -> Option<Version> {
    let p = partial(s.trim())?;
    Some((p.major?, p.minor?, p.patch?))
}

/// The bounds of one comparator set (the part between two `||`).
fn comparator_set(set: &str) -> Option<Vec<Bound>> {
    let set = set.trim();
    if let Some((low, high)) = set.split_once(" - ") {
        return hyphen(low.trim(), high.trim());
    }
    // An operator may stand apart from its version (`>= 1.2.3`): glue it to the next word.
    let mut words: Vec<String> = Vec::new();
    let mut pending = String::new();
    for word in set.split_whitespace() {
        if !word.is_empty()
            && word
                .chars()
                .all(|c| matches!(c, '<' | '>' | '=' | '~' | '^'))
        {
            pending.push_str(word);
            continue;
        }
        words.push(format!("{pending}{word}"));
        pending.clear();
    }
    if !pending.is_empty() {
        return None;
    }
    if words.is_empty() {
        // An empty range is `*`.
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for word in &words {
        out.extend(comparator(word)?);
    }
    Some(out)
}

/// `low - high`: inclusive of `low` with its missing parts as zero; inclusive of a full `high`,
/// and below the next major or minor of a partial one.
fn hyphen(low: &str, high: &str) -> Option<Vec<Bound>> {
    let lo = partial(low)?;
    let hi = partial(high)?;
    let mut out = Vec::new();
    if let Some(major) = lo.major {
        out.push(Bound::Ge((
            major,
            lo.minor.unwrap_or(0),
            lo.patch.unwrap_or(0),
        )));
    }
    match (hi.major, hi.minor, hi.patch) {
        (None, _, _) => {}
        (Some(m), None, _) => out.push(Bound::Lt((next(m)?, 0, 0))),
        (Some(m), Some(n), None) => out.push(Bound::Lt((m, next(n)?, 0))),
        (Some(m), Some(n), Some(p)) => out.push(Bound::Le((m, n, p))),
    }
    Some(out)
}

/// The number after `n`, or `None` when `n` is the largest a part can hold: a client lockfile
/// can write any number, and a bound past it is not a range read here (never a panic, never a
/// wrap to zero).
fn next(n: u64) -> Option<u64> {
    n.checked_add(1)
}

/// The bounds of one comparator: an operator and a partial version.
fn comparator(word: &str) -> Option<Vec<Bound>> {
    let (op, rest) = ["~>", ">=", "<=", ">", "<", "=", "^", "~"]
        .iter()
        .find_map(|op| word.strip_prefix(op).map(|rest| (*op, rest)))
        .unwrap_or(("", word));
    let p = partial(rest)?;
    let (major, minor, patch) = (p.major, p.minor, p.patch);
    let any = Vec::new;
    Some(match op {
        "^" => match (major, minor, patch) {
            (None, _, _) => any(),
            (Some(m), None, _) => vec![Bound::Ge((m, 0, 0)), Bound::Lt((next(m)?, 0, 0))],
            (Some(0), Some(n), None) => vec![Bound::Ge((0, n, 0)), Bound::Lt((0, next(n)?, 0))],
            (Some(m), Some(n), None) => vec![Bound::Ge((m, n, 0)), Bound::Lt((next(m)?, 0, 0))],
            (Some(0), Some(0), Some(q)) => vec![Bound::Ge((0, 0, q)), Bound::Lt((0, 0, next(q)?))],
            (Some(0), Some(n), Some(q)) => vec![Bound::Ge((0, n, q)), Bound::Lt((0, next(n)?, 0))],
            (Some(m), Some(n), Some(q)) => vec![Bound::Ge((m, n, q)), Bound::Lt((next(m)?, 0, 0))],
        },
        "~" | "~>" => match (major, minor, patch) {
            (None, _, _) => any(),
            (Some(m), None, _) => vec![Bound::Ge((m, 0, 0)), Bound::Lt((next(m)?, 0, 0))],
            (Some(m), Some(n), q) => {
                vec![
                    Bound::Ge((m, n, q.unwrap_or(0))),
                    Bound::Lt((m, next(n)?, 0)),
                ]
            }
        },
        "" | "=" => match (major, minor, patch) {
            (None, _, _) => any(),
            (Some(m), None, _) => vec![Bound::Ge((m, 0, 0)), Bound::Lt((next(m)?, 0, 0))],
            (Some(m), Some(n), None) => vec![Bound::Ge((m, n, 0)), Bound::Lt((m, next(n)?, 0))],
            (Some(m), Some(n), Some(q)) => vec![Bound::Eq((m, n, q))],
        },
        ">" => match (major, minor, patch) {
            (None, _, _) => vec![Bound::Never],
            (Some(m), None, _) => vec![Bound::Ge((next(m)?, 0, 0))],
            (Some(m), Some(n), None) => vec![Bound::Ge((m, next(n)?, 0))],
            (Some(m), Some(n), Some(q)) => vec![Bound::Gt((m, n, q))],
        },
        ">=" => match major {
            None => any(),
            Some(m) => vec![Bound::Ge((m, minor.unwrap_or(0), patch.unwrap_or(0)))],
        },
        "<" => match major {
            None => vec![Bound::Never],
            Some(m) => vec![Bound::Lt((m, minor.unwrap_or(0), patch.unwrap_or(0)))],
        },
        "<=" => match (major, minor, patch) {
            (None, _, _) => any(),
            (Some(m), None, _) => vec![Bound::Lt((next(m)?, 0, 0))],
            (Some(m), Some(n), None) => vec![Bound::Lt((m, next(n)?, 0))],
            (Some(m), Some(n), Some(q)) => vec![Bound::Le((m, n, q))],
        },
        _ => return None,
    })
}

/// A partial version: up to three dot-separated parts, each a number or a wildcard, with an
/// optional leading `v` or `=` and build suffix. A prerelease, a wildcard followed by a number,
/// a fourth part and any other text are not read.
fn partial(s: &str) -> Option<Partial> {
    let s = s.trim();
    let s = s.strip_prefix('=').unwrap_or(s).trim_start();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    let s = s.split_once('+').map_or(s, |(core, _)| core);
    if s.contains('-') {
        return None;
    }
    if s.is_empty() {
        return Some(Partial {
            major: None,
            minor: None,
            patch: None,
        });
    }
    let mut parts: Vec<Option<u64>> = Vec::new();
    for part in s.split('.') {
        let read = match part {
            "x" | "X" | "*" => None,
            digits if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
                Some(digits.parse::<u64>().ok()?)
            }
            _ => return None,
        };
        parts.push(read);
    }
    if parts.len() > 3 {
        return None;
    }
    // A number after a wildcard (`1.x.3`) is not a range npm writes.
    if parts.windows(2).any(|w| w[0].is_none() && w[1].is_some()) {
        return None;
    }
    Some(Partial {
        major: parts.first().copied().flatten(),
        minor: parts.get(1).copied().flatten(),
        patch: parts.get(2).copied().flatten(),
    })
}

#[cfg(test)]
mod tests {
    use super::{all_at_or_after, allows};

    #[test]
    fn a_range_is_on_one_side_of_a_version_or_not_known() {
        for (range, expected) in [
            ("^6.0.0", Some(true)),
            ("~6.1", Some(true)),
            (">=6", Some(true)),
            ("7.x", Some(true)),
            ("6.0.0", Some(true)),
            ("^6.0.0 || ^7.0.0", Some(true)),
            ("^5.9.0", Some(false)),
            ("<6", Some(false)),
            ("<=5.9.3", Some(false)),
            ("5.0.0 - 5.9", Some(false)),
            (">=5.4 <6.0.0", Some(false)),
            ("^4.0.0 || ~5.9.3", Some(false)),
            // Both sides, or nothing that can be read.
            (">=5.0.0", None),
            (">=5 <7", None),
            ("<=6.0.0", None),
            ("*", None),
            ("", None),
            ("^5.0.0 || ^6.0.0", None),
            ("latest", None),
            ("catalog:", None),
            ("workspace:*", None),
            ("^6.0.0-beta.1", None),
            (">*", None),
            (">=7 <6", None),
        ] {
            assert_eq!(all_at_or_after(range, (6, 0, 0)), expected, "{range}");
        }
    }

    #[test]
    fn caret_ranges_follow_the_left_most_non_zero_part() {
        for (range, version, expected) in [
            ("^6.0.0", "6.2.0", true),
            ("^6.0.0", "7.0.0", false),
            ("^6.3.0", "6.2.0", false),
            ("^0.2.3", "0.2.9", true),
            ("^0.2.3", "0.3.0", false),
            ("^0.0.3", "0.0.3", true),
            ("^0.0.3", "0.0.4", false),
            ("^1.2", "1.9.0", true),
            ("^0.0", "0.0.9", true),
            ("^0.0", "0.1.0", false),
            ("^0", "0.9.9", true),
            ("^0", "1.0.0", false),
            ("^1.x", "1.5.0", true),
            ("^0.x", "0.5.0", true),
            ("^0.0.x", "0.0.5", true),
            ("^0.0.x", "0.1.0", false),
        ] {
            assert_eq!(allows(range, version), Some(expected), "{range} {version}");
        }
    }

    #[test]
    fn tilde_ranges_allow_patch_level_changes() {
        for (range, version, expected) in [
            ("~6.0.0", "6.0.9", true),
            ("~6.0.0", "6.2.0", false),
            ("~6.0", "6.0.4", true),
            ("~6", "6.9.0", true),
            ("~6", "7.0.0", false),
            ("~>6.0.1", "6.0.4", true),
            ("~6.0.5", "6.0.4", false),
        ] {
            assert_eq!(allows(range, version), Some(expected), "{range} {version}");
        }
    }

    #[test]
    fn x_ranges_exact_versions_and_wildcards() {
        for (range, version, expected) in [
            ("*", "9.9.9", true),
            ("", "1.0.0", true),
            ("x", "1.0.0", true),
            ("6.x", "6.2.0", true),
            ("6.0.x", "6.2.0", false),
            ("6.2.*", "6.2.7", true),
            ("6", "6.2.0", true),
            ("6.0.1", "6.2.0", false),
            ("=6.2.0", "6.2.0", true),
            ("v6.2.0", "6.2.0", true),
            ("6.2.0+build.1", "6.2.0", true),
        ] {
            assert_eq!(allows(range, version), Some(expected), "{range} {version}");
        }
    }

    #[test]
    fn comparators_sets_unions_and_hyphens() {
        for (range, version, expected) in [
            (">=6.0.0 <6.2.0", "6.2.0", false),
            (">=6.0.0 <6.3.0", "6.2.0", true),
            (">= 6.0.0 < 7", "6.2.0", true),
            (">6.2.0", "6.2.0", false),
            (">6.1", "6.2.0", true),
            (">6", "6.2.0", false),
            ("<=6.2.0", "6.2.0", true),
            ("<=6.1", "6.2.0", false),
            ("<=6", "6.9.0", true),
            ("<6", "6.0.0", false),
            ("^5.0.0 || ^6.0.0", "6.2.0", true),
            ("^4.0.0 || ~6.0.0", "6.2.0", false),
            ("6.0.0 - 6.2.0", "6.2.0", true),
            ("6.0.0 - 6.1", "6.2.0", false),
            ("6.0.0 - 6", "6.9.0", true),
            ("6.3 - 7", "6.2.0", false),
            (">*", "1.0.0", false),
        ] {
            assert_eq!(allows(range, version), Some(expected), "{range} {version}");
        }
    }

    #[test]
    fn a_part_at_the_largest_number_is_not_known_and_never_overflows() {
        // A client lockfile can write any number. Every bound that needs the next major, minor
        // or patch of `u64::MAX` has no such number: the range is not read (#827 round 1), never
        // a panic and never a wrap to zero.
        const MAX: &str = "18446744073709551615";
        for range in [
            format!("^{MAX}"),
            format!("^0.{MAX}"),
            format!("^0.0.{MAX}"),
            format!("~{MAX}"),
            format!("~1.{MAX}"),
            MAX.to_string(),
            format!("1.{MAX}"),
            format!(">{MAX}"),
            format!(">1.{MAX}"),
            format!("<={MAX}"),
            format!("<=1.{MAX}"),
            format!("1.0.0 - {MAX}"),
            format!("1.0.0 - 1.{MAX}"),
            format!("^6.0.0 || ^{MAX}"),
        ] {
            assert_eq!(allows(&range, "6.2.0"), None, "{range}");
        }
        // A bound that needs no next number still reads.
        assert_eq!(allows(&format!(">={MAX}.0.0"), "6.2.0"), Some(false));
        assert_eq!(allows(&format!("<{MAX}"), "6.2.0"), Some(true));
    }

    #[test]
    fn what_is_not_read_is_not_known() {
        for (range, version) in [
            ("latest", "6.2.0"),
            ("npm:other-qs@^6.0.0", "6.2.0"),
            ("git+https://example.com/qs.git", "6.2.0"),
            ("file:../qs", "6.2.0"),
            ("github:acme/qs", "6.2.0"),
            ("^6.0.0-beta.1", "6.2.0"),
            ("^6.0.0", "6.2.0-rc.1"),
            ("^6.0.0", "6.2"),
            ("1.x.3", "1.2.3"),
            ("1.2.3.4", "1.2.3"),
            (">=", "1.2.3"),
            ("^6.0.0 || latest", "6.2.0"),
        ] {
            assert_eq!(allows(range, version), None, "{range} {version}");
        }
    }
}
