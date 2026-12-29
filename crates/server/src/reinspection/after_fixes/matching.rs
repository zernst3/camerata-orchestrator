//! Which places of the later inspection are the delivered ones.
//!
//! A place matches by where it is or by its code, and always by its rule. Never by the headline:
//! the AI writes it, and it differs from one inspection to the next. Each new place matches one
//! delivered place at most.
//!
//! 1. **Same place:** the delivered line, followed to the final commit, within [`WINDOW`] lines,
//!    or in the lines that replaced it. The nearest first.
//! 2. **Same code in the same file**, the nearest first.
//! 3. **Same code in another file.** Only for a place that neither step found and that the direct
//!    check does not say is still there.

use std::collections::{BTreeMap, BTreeSet};

use super::evidence::repo_key;
use crate::reinspection::delivered::{DeliveredPlace, DeliveredRow};
use crate::reinspection::diff_map::{DiffMap, LineError, LineFate, LineSpan, PathFate};

/// How many lines a place may be off after it was followed to the final commit.
pub const WINDOW: usize = 3;

/// The shortest code that identifies a place on its own.
pub const SHORTEST_CODE: usize = 8;

/// Where a delivered place is at the final commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    /// In `path`: at `line`, or in the lines of `replaced`, or somewhere in the file when neither
    /// is known.
    At {
        path: String,
        line: Option<usize>,
        replaced: Option<LineSpan>,
    },
    FileRemoved,
    /// The place can't be followed.
    Unknown,
}

impl Target {
    pub(super) fn of(place: &DeliveredPlace, map: Option<&DiffMap>) -> Self {
        let Some(map) = map else {
            return Self::Unknown;
        };
        let whole_file = || match map.path_fate(&place.path) {
            Ok(PathFate::Same) => Self::At {
                path: place.path.clone(),
                line: None,
                replaced: None,
            },
            Ok(PathFate::RenamedTo(path)) => Self::At {
                path,
                line: None,
                replaced: None,
            },
            Ok(PathFate::Removed) => Self::FileRemoved,
            Err(_) => Self::Unknown,
        };
        match map.map_line(&place.path, place.line) {
            Ok(LineFate::Kept { path, line }) => Self::At {
                path,
                line: Some(line),
                replaced: None,
            },
            Ok(LineFate::Deleted { path, replaced_by }) => Self::At {
                path,
                line: None,
                replaced: Some(replaced_by),
            },
            Ok(LineFate::FileRemoved) => Self::FileRemoved,
            Err(LineError::NotALine | LineError::BinaryChanged { .. }) => whole_file(),
            Err(LineError::NotARepositoryPath { .. }) => Self::Unknown,
        }
    }

    /// The file and the line to name for this place, when it still has one.
    pub(super) fn place(&self) -> Option<(&str, usize)> {
        match self {
            Self::At {
                path,
                line,
                replaced,
            } => Some((
                path,
                line.or_else(|| replaced.map(|r| r.start.max(1)))
                    .unwrap_or(0),
            )),
            Self::FileRemoved | Self::Unknown => None,
        }
    }

    /// How far `line` of `path` is from this place; `None` when it is out of reach.
    fn distance(&self, path: &str, at: usize) -> Option<usize> {
        let Self::At {
            path: here,
            line,
            replaced,
        } = self
        else {
            return None;
        };
        if here != path {
            return None;
        }
        let off = match (line, replaced) {
            // The delivered place or the new one names the file only.
            (None, None) => return Some(0),
            _ if at == 0 => return Some(0),
            (Some(line), _) => line.abs_diff(at),
            (None, Some(span)) => {
                let last = (span.start + span.len.max(1) - 1).max(span.start);
                if at < span.start {
                    span.start - at
                } else {
                    at.saturating_sub(last)
                }
            }
        };
        (off <= WINDOW).then_some(off)
    }
}

/// A delivered place to look for.
pub(super) struct Wanted<'a> {
    pub row: &'a DeliveredRow,
    pub place: &'a DeliveredPlace,
    pub target: Target,
    /// The direct check says that the problem is still at this place, so nothing found elsewhere
    /// is this one.
    pub still_there: bool,
}

/// A place the later inspection reported.
#[derive(Clone, Copy)]
pub(super) struct Reported<'a> {
    pub row: &'a DeliveredRow,
    pub place: &'a DeliveredPlace,
}

/// What was found for a delivered place, as positions in the reported places.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Found {
    pub here: Option<usize>,
    pub elsewhere: Vec<usize>,
    /// The same code is in another file, but another delivered place of the same code could be
    /// the one that moved there.
    pub unclear: bool,
}

/// `code` with its spacing evened out, so that a new indentation is still the same code.
pub(super) fn code_key(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether both quote the same code, long enough to identify it.
fn same_code(a: &DeliveredPlace, b: &DeliveredPlace) -> bool {
    let key = code_key(&a.code);
    key.chars().count() >= SHORTEST_CODE && key == code_key(&b.code)
}

/// Whether both name a rule they share.
pub(super) fn same_rule(wanted: &Wanted, new: &Reported) -> bool {
    fn rules<'r>(row: &'r DeliveredRow, place: &'r DeliveredPlace) -> BTreeSet<&'r str> {
        row.also_rules
            .iter()
            .map(String::as_str)
            .chain([place.rule_id.as_str()])
            .filter(|id| !id.is_empty())
            .collect()
    }
    !rules(wanted.row, wanted.place).is_disjoint(&rules(new.row, new.place))
}

/// Whether two places are the same fault as far as code and rule say.
pub(super) fn is_copy(wanted: &Wanted, new: &Reported) -> bool {
    same_rule(wanted, new) && same_code(wanted.place, new.place)
}

/// How far a report is from a wanted place in one step; `None` when that step does not match them.
type Distance = dyn Fn(&Wanted, &Reported) -> Option<usize>;

/// Match every wanted place. See the module docs.
pub(super) fn matches(wanted: &[Wanted], reported: &[Reported]) -> Vec<Found> {
    let mut found = vec![Found::default(); wanted.len()];
    let mut taken = vec![false; reported.len()];

    let near = |w: &Wanted, r: &Reported| {
        (repo_key(&w.place.repo) == repo_key(&r.place.repo) && same_rule(w, r))
            .then(|| w.target.distance(&r.place.path, r.place.line))
            .flatten()
    };
    let same_file = |w: &Wanted, r: &Reported| {
        let (path, line) = w.target.place()?;
        (repo_key(&w.place.repo) == repo_key(&r.place.repo)
            && path == r.place.path
            && is_copy(w, r))
        .then(|| line.abs_diff(r.place.line))
    };
    let steps: [&Distance; 2] = [&near, &same_file];
    for distance in steps {
        let mut pairs: Vec<(usize, usize, usize)> = Vec::new();
        for (w, want) in wanted.iter().enumerate() {
            for (r, new) in reported.iter().enumerate() {
                if let Some(off) = distance(want, new) {
                    pairs.push((off, w, r));
                }
            }
        }
        pairs.sort_unstable();
        for (_, w, r) in pairs {
            if found[w].here.is_none() && !taken[r] {
                found[w].here = Some(r);
                taken[r] = true;
            }
        }
    }

    // The same code in other files: the places left over, by code and rule.
    let mut candidates: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (w, want) in wanted.iter().enumerate() {
        if found[w].here.is_none() && !want.still_there {
            let of_it = (0..reported.len()).filter(|&r| !taken[r] && is_copy(want, &reported[r]));
            candidates.insert(w, of_it.collect());
        }
    }
    let claims = |r: usize| candidates.values().filter(|c| c.contains(&r)).count();
    let mut given: BTreeSet<usize> = BTreeSet::new();
    for (&w, places) in &candidates {
        // One delivered place for this code: every copy is where it went. Several: one each.
        let alone = places.iter().all(|&r| claims(r) == 1);
        let mine: Vec<usize> = if alone {
            places.clone()
        } else {
            places
                .iter()
                .copied()
                .find(|r| !given.contains(r))
                .into_iter()
                .collect()
        };
        given.extend(&mine);
        found[w].unclear = mine.is_empty() && !places.is_empty();
        found[w].elsewhere = mine;
    }
    found
}
