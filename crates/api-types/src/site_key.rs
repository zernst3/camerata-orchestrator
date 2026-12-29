//! The stable site key: the name of one finding row (one place in one file) that survives a
//! rerun, defined once for every crate that needs it.
//!
//! A decision or an edit a reviewer makes on a site must still find that site after the scan is
//! run again, so the key cannot contain the line number: an edit above the site moves the line
//! and would orphan the decision. It is the repo, the path and the [`fingerprint`] of the rule
//! id plus the whitespace-collapsed snippet (the identity the suppression baseline and
//! `repeatability` already use), plus an ordinal that tells apart the rare case of the same
//! fingerprint appearing more than once in one file in one run (a repeated line, or dependency
//! advisories whose snippet is `package@version`).
//!
//! The ordinal is assigned in line order, then advisory id, then the order the rows arrived in,
//! so the same set of rows always gets the same ordinals no matter which order they are given
//! in (see [`assign_ordinals`]). The server's `Finding`, the review UI's `FindingView` and the
//! export code all build their key through this module, so the three can never disagree.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fingerprint::{fingerprint, fnv1a};

/// The calls of a row that stands for every one of its kind between an app and one other end
/// (#1776). Its key is made of these and not of the place and the code of its first call: another
/// call may come first in the next run, and a decision about these calls says nothing about a new
/// one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllCalls {
    /// The other end and the kind of difference, in words. It stands for the path in the key.
    pub between: String,
    /// Over all calls without their lines, in any order. It stands for the code in the key.
    pub fingerprint: String,
    pub calls: Vec<OneCall>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OneCall {
    /// What it asks for, the file it stands in and the names that differ.
    pub what: String,
    pub line: usize,
}

/// What changed between the calls of a row in an earlier run and now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallsSince {
    /// The calls that an earlier decision did not cover, each in words.
    pub new: Vec<String>,
    /// How many calls are not there any more.
    pub gone: usize,
}

impl AllCalls {
    pub fn new(between: String, calls: Vec<OneCall>) -> Self {
        let mut all: Vec<&str> = calls.iter().map(|c| c.what.as_str()).collect();
        all.sort_unstable();
        AllCalls {
            between,
            fingerprint: format!("{:016x}", fnv1a(&all.join("\n"))),
            calls,
        }
    }

    /// The same call twice counts twice: the second one is new when the earlier run had one.
    pub fn since(&self, earlier: &AllCalls) -> CallsSince {
        let mut left: Vec<&OneCall> = earlier.calls.iter().collect();
        let mut take = |is_it: &dyn Fn(&OneCall) -> bool| {
            let at = left.iter().position(|one| is_it(one));
            at.map(|at| left.swap_remove(at)).is_some()
        };
        let new: Vec<&OneCall> = self
            .calls
            .iter()
            .filter(|one| !take(&|o| o == *one))
            .collect();
        let new = new.into_iter().filter(|one| !take(&|o| o.what == one.what));
        let new = new.map(|one| format!("{}, line {}", one.what, one.line));
        let new = new.collect();
        CallsSince {
            new,
            gone: left.len(),
        }
    }
}

#[cfg(feature = "scale-counters")]
thread_local! {
    static SCALE_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Count one row the site key helper visits. Enabled only by the `scale-counters` feature, which
/// `camerata-server`'s dev-dependencies turn on for the review tree scale test (#1174).
#[cfg(feature = "scale-counters")]
fn tick_scale_count() {
    SCALE_COUNT.with(|c| c.set(c.get() + 1));
}

/// Set the keying work count on this thread to zero. Enabled by the `scale-counters` feature.
#[cfg(feature = "scale-counters")]
pub fn reset_scale_count() {
    SCALE_COUNT.with(|c| c.set(0));
}

/// The keying work counted on this thread since the last reset. Enabled by the
/// `scale-counters` feature.
#[cfg(feature = "scale-counters")]
pub fn scale_count() -> u64 {
    SCALE_COUNT.with(std::cell::Cell::get)
}

/// The key of one site. `ordinal` is 0 unless the same (repo, path, fingerprint) occurs more
/// than once in a run; see [`assign_ordinals`].
pub fn site_key(repo: &str, path: &str, rule_id: &str, snippet: &str, ordinal: usize) -> String {
    format!(
        "{repo}\u{0}{path}\u{0}{}\u{0}{ordinal}",
        fingerprint(rule_id, snippet)
    )
}

/// `key` without its ordinal: the same for every place of a file with the same code.
pub fn without_ordinal(key: &str) -> &str {
    key.rsplit_once('\u{0}').map_or(key, |(code, _)| code)
}

/// What the ordinal assignment needs to know about one row.
#[derive(Debug, Clone, Copy)]
pub struct SiteKeyRow<'a> {
    pub repo: &'a str,
    pub path: &'a str,
    pub rule_id: &'a str,
    pub snippet: &'a str,
    /// The row's line. Used only to order rows that share a fingerprint; never part of the key.
    pub line: usize,
    /// The advisory id of a dependency row (empty for every other row). Orders two advisories
    /// on one package version in one lockfile.
    pub advisory: &'a str,
}

/// The ordinal of each row, in the order the rows were given. Rows that share (repo, path,
/// fingerprint) are numbered 0, 1, 2 ... by line, then advisory id; rows that tie on both keep
/// the order they arrived in. A row that is alone in its group gets 0.
pub fn assign_ordinals(rows: &[SiteKeyRow<'_>]) -> Vec<usize> {
    let mut groups: BTreeMap<(&str, &str, String), Vec<usize>> = BTreeMap::new();
    for (i, r) in rows.iter().enumerate() {
        #[cfg(feature = "scale-counters")]
        tick_scale_count();
        groups
            .entry((r.repo, r.path, fingerprint(r.rule_id, r.snippet)))
            .or_default()
            .push(i);
    }
    let mut ordinals = vec![0; rows.len()];
    for members in groups.values_mut() {
        // `sort_by_key` is stable, so rows tied on line and advisory keep their arrival order.
        members.sort_by_key(|&i| (rows[i].line, rows[i].advisory));
        for (ordinal, &i) in members.iter().enumerate() {
            #[cfg(feature = "scale-counters")]
            tick_scale_count();
            ordinals[i] = ordinal;
        }
    }
    ordinals
}

/// The key of each row, in the order the rows were given.
pub fn site_keys(rows: &[SiteKeyRow<'_>]) -> Vec<String> {
    assign_ordinals(rows)
        .into_iter()
        .zip(rows)
        .map(|(ordinal, r)| {
            #[cfg(feature = "scale-counters")]
            tick_scale_count();
            site_key(r.repo, r.path, r.rule_id, r.snippet, ordinal)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row<'a>(snippet: &'a str, line: usize, advisory: &'a str) -> SiteKeyRow<'a> {
        SiteKeyRow {
            repo: "acme/app",
            path: "src/a.rs",
            rule_id: "SEC-1",
            snippet,
            line,
            advisory,
        }
    }

    #[test]
    fn site_key_is_unchanged_when_the_line_moves() {
        let before = site_keys(&[row("let t = 1;", 10, "")]);
        let after = site_keys(&[row("let t = 1;", 57, "")]);
        assert_eq!(before, after);
        // Reformatting the snippet (whitespace) is not a change to the site either.
        assert_eq!(before, site_keys(&[row("  let   t = 1;\n", 10, "")]));
    }

    #[test]
    fn site_key_changes_when_the_snippet_changes() {
        let a = site_key("acme/app", "src/a.rs", "SEC-1", "let t = 1;", 0);
        assert_ne!(
            a,
            site_key("acme/app", "src/a.rs", "SEC-1", "let t = 2;", 0)
        );
        assert_ne!(
            a,
            site_key("acme/app", "src/a.rs", "SEC-2", "let t = 1;", 0)
        );
        assert_ne!(
            a,
            site_key("acme/app", "src/b.rs", "SEC-1", "let t = 1;", 0)
        );
        assert_ne!(
            a,
            site_key("acme/other", "src/a.rs", "SEC-1", "let t = 1;", 0)
        );
        assert_ne!(
            a,
            site_key("acme/app", "src/a.rs", "SEC-1", "let t = 1;", 1)
        );
    }

    #[test]
    fn the_calls_of_a_row_are_known_again_by_what_they_ask() {
        let call = |what: &str, line| OneCall {
            what: what.to_string(),
            line,
        };
        let of = |calls: &[(&str, usize)]| {
            let calls = calls.iter().map(|(what, line)| call(what, *line)).collect();
            AllCalls::new("acme/api".to_string(), calls)
        };
        let before = of(&[("a", 1), ("b", 2), ("b", 9)]);
        // Another order and other lines are the same calls.
        let moved = of(&[("b", 4), ("b", 12), ("a", 8)]);
        assert_eq!(before.fingerprint, moved.fingerprint);
        assert_eq!(moved.since(&before), CallsSince::default());
        // The same call once more is a new one, and the one at the old line is not it.
        let more = of(&[("b", 1), ("b", 2), ("b", 9), ("c", 3)]);
        assert_ne!(before.fingerprint, more.fingerprint);
        let since = more.since(&before);
        assert_eq!(since.new, ["b, line 1", "c, line 3"]);
        assert_eq!(since.gone, 1);
    }

    #[test]
    fn site_key_has_the_documented_shape() {
        assert_eq!(
            site_key("acme/app", "src/a.rs", "SEC-X", "let t = \"abc\";", 2),
            "acme/app\u{0}src/a.rs\u{0}61727d97b8fb274a\u{0}2"
        );
    }

    #[test]
    fn site_key_ordinal_is_assigned_in_line_order_and_is_stable() {
        // The same text on lines 30, 4 and 12, given in a scrambled order.
        let rows = [
            row("x()", 30, ""),
            row("x()", 4, ""),
            row("x()", 12, ""),
            row("y()", 99, ""),
        ];
        assert_eq!(assign_ordinals(&rows), vec![2, 0, 1, 0]);
        // Any other arrival order gives each row the same key.
        let keys = site_keys(&rows);
        let reversed: Vec<_> = rows.iter().rev().copied().collect();
        let mut reversed_keys = site_keys(&reversed);
        reversed_keys.reverse();
        assert_eq!(keys, reversed_keys);
        // Advisories on one package version are told apart by advisory id after the line.
        let deps = [
            row("lodash@4.0.0", 1, "GHSA-b"),
            row("lodash@4.0.0", 1, "GHSA-a"),
        ];
        assert_eq!(assign_ordinals(&deps), vec![1, 0]);
        // Rows that tie on everything keep their arrival order.
        let ties = [row("z()", 5, ""), row("z()", 5, "")];
        assert_eq!(assign_ordinals(&ties), vec![0, 1]);
        // A run is deterministic.
        assert_eq!(site_keys(&rows), site_keys(&rows));
        // Different files or repos never share a group, so each starts at 0.
        let mut other = row("x()", 4, "");
        other.path = "src/b.rs";
        assert_eq!(assign_ordinals(&[row("x()", 4, ""), other]), vec![0, 0]);
    }
}
