//! How the statuses are found: from the frozen rows, the changes between the two commits and the
//! evidence.

use std::collections::{BTreeMap, BTreeSet};

use super::super::evidence::{
    repo_key, CheckedBy, DirectAnswer, Evidence, FileRead, Files, RecordedFix, Verdict,
};
use super::super::matching::{
    code_key, is_copy, matches, same_rule, Found, Reported, Target, Wanted,
};
use super::super::matching::{SHORTEST_CODE, WINDOW};
use super::search::{dense, masked, ChangedTexts, Copy, LineAt};
use super::{
    only_in_other_files, read_enough, At, ChangedFile, FixStatus, NewProblem, PlaceOutcome,
    PlaceStatus, ProblemStatus, Verification, Why,
};
use crate::fix_record_agreement::{agrees, held_sentence, RecordClaim};
use crate::reinspection::delivered::{
    DeliveredDecision, DeliveredRow, DeliveredRows, Producer, RowId,
};
use crate::reinspection::diff_map::DiffMap;
use crate::reinspection::earlier::{EarlierInspection, LinkPurpose};

/// The kind of a row that says that a rule could not be completed.
const NOT_COMPLETED: &str = "not_assessed";

/// Why no status can be given. [`std::fmt::Display`] is the sentence the owner reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyRefusal {
    #[error("This inspection reads changed code only. It does not check the fixes.")]
    WrongPurpose,
    #[error("The kept rows belong to another package than the one the client holds.")]
    OtherPackage,
    #[error("The changes in {repo} are not known, so no problem in it can be followed.")]
    NoMap { repo: String },
}

/// The status of every problem in `delivered`. `maps` has the changes of each repository of
/// `original`, by its name.
///
/// # Errors
/// [`VerifyRefusal`] when the inputs do not belong together.
pub fn verify(
    original: &EarlierInspection,
    delivered: &DeliveredRows,
    maps: &BTreeMap<String, DiffMap>,
    evidence: &Evidence,
) -> Result<Verification, VerifyRefusal> {
    if original.purpose != LinkPurpose::AfterFixes {
        return Err(VerifyRefusal::WrongPurpose);
    }
    if original.package != delivered.package {
        return Err(VerifyRefusal::OtherPackage);
    }
    let maps: BTreeMap<String, &DiffMap> = maps.iter().map(|(r, m)| (repo_key(r), m)).collect();
    if let Some(pair) = original
        .repos
        .iter()
        .find(|pair| !maps.contains_key(&repo_key(&pair.repo)))
    {
        return Err(VerifyRefusal::NoMap {
            repo: pair.repo.clone(),
        });
    }
    let changed: Vec<ChangedFile> = {
        let files = Files::new(&evidence.files);
        let of_repo = |pair: &crate::reinspection::earlier::CommitPair| {
            maps[&repo_key(&pair.repo)]
                .changed_paths()
                .into_iter()
                .map(|path| ChangedFile {
                    repo: pair.repo.clone(),
                    path: path.to_string(),
                    read: files.read(&pair.repo, path),
                })
                .collect::<Vec<_>>()
        };
        original.repos.iter().flat_map(of_repo).collect()
    };
    let files = Files::new(&evidence.files);
    let look = Look {
        original,
        maps,
        texts: ChangedTexts::new(&changed, &files),
        files,
        changed: &changed,
        evidence,
        not_completed: rules_not_completed(&evidence.found),
    };

    let problems = delivered.problems();
    let mut wanted = Vec::new();
    // For each wanted place: the problem it belongs to and its answer.
    let mut of = Vec::new();
    for (p, (head, carried)) in problems.iter().enumerate() {
        for row in std::iter::once(head).chain(carried) {
            for (i, place) in row.places.iter().enumerate() {
                let target = Target::of(place, look.maps.get(&repo_key(&place.repo)).copied());
                let answer = look.answer(row, i, &target);
                // At a place that is gone nothing can still be there: it may have moved.
                let still_there = target.place().is_some()
                    && matches!(&answer, Some((a, _)) if a.verdict == Verdict::StillPresent);
                wanted.push(Wanted {
                    row,
                    place,
                    target,
                    still_there,
                });
                of.push((p, answer));
            }
        }
    }
    let reported: Vec<Reported> = evidence
        .found
        .iter()
        .filter(|row| row.is_problem())
        .flat_map(|row| row.places.iter().map(move |place| Reported { row, place }))
        .collect();
    let found = matches(&wanted, &reported);

    let after = After::new(&wanted, &found, &reported);
    let mut places: Vec<Vec<PlaceStatus>> = vec![Vec::new(); problems.len()];
    for ((want, found), (p, answer)) in wanted.iter().zip(&found).zip(of) {
        places[p].push(look.place(want, found, answer, &after));
    }
    let statuses = problems
        .iter()
        .zip(places)
        .map(|((head, carried), places)| look.problem(head, carried, places))
        .collect();
    Ok(Verification {
        original: original.clone(),
        report: evidence.report.clone(),
        inspected_at: evidence.inspected_at.clone(),
        problems: statuses,
        new_problems: look.new_problems(&wanted, &after.new),
        rules: evidence.rules.clone(),
        not_completed: look.not_completed.iter().cloned().collect(),
        has_fix_record: evidence.fixes.is_some(),
        changed,
    })
}

/// The rules the later inspection could not complete: it says so with a row for each, which is no
/// problem itself. Nothing found by such a rule says nothing.
fn rules_not_completed(found: &[DeliveredRow]) -> BTreeSet<String> {
    found
        .iter()
        .filter(|row| row.kind == NOT_COMPLETED)
        .filter_map(|row| row.own_place())
        .map(|place| place.rule_id.clone())
        .collect()
}

/// What the matching leaves for the places nothing was found for.
struct After<'a> {
    reported: &'a [Reported<'a>],
    /// What was reported and is no delivered problem. A row that was matched can still name a
    /// place that no delivered row had, for example a copy: that place counts as new.
    new: Vec<&'a Reported<'a>>,
    /// The lines that belong to a delivered place, by its code: where it still is unchanged
    /// (`None` beside it) and what was matched to it, as a position in `reported`.
    known: BTreeMap<String, Vec<(LineAt, Option<usize>)>>,
}

impl<'a> After<'a> {
    fn new(wanted: &[Wanted], found: &[Found], reported: &'a [Reported<'a>]) -> Self {
        let mut matched: Vec<&Reported> = Vec::new();
        let mut known: BTreeMap<String, Vec<(LineAt, Option<usize>)>> = BTreeMap::new();
        for (want, found) in wanted.iter().zip(found) {
            let lines = known.entry(dense(&want.place.code)).or_default();
            if let Target::At {
                path,
                line: Some(line),
                ..
            } = &want.target
            {
                let at = (repo_key(&want.place.repo), path.clone(), *line);
                lines.push((at, None));
            }
            for &r in found.here.iter().chain(&found.elsewhere) {
                matched.push(&reported[r]);
                let at = reported[r].place;
                lines.push(((repo_key(&at.repo), at.path.clone(), at.line), Some(r)));
            }
        }
        let is_matched = |new: &&Reported| {
            matched.iter().any(|m| {
                m.row.id == new.row.id
                    && repo_key(&m.place.repo) == repo_key(&new.place.repo)
                    && m.place.path == new.place.path
                    && m.place.line.abs_diff(new.place.line) <= WINDOW
            })
        };
        let new = reported.iter().filter(|new| !is_matched(new)).collect();
        Self {
            reported,
            new,
            known,
        }
    }

    /// The lines where `code` is another delivered problem's, or `want`'s own, and not one that
    /// moved. What was reported under other rules only does not speak for `want`: two rules can
    /// quote the same line, and the report of one says nothing about the other.
    fn known(&self, want: &Wanted, code: &str) -> Vec<LineAt> {
        let lines = self.known.get(code).map_or(&[][..], Vec::as_slice);
        lines
            .iter()
            .filter(|(_, by)| by.is_none_or(|r| same_rule(want, &self.reported[r])))
            .map(|(at, _)| at.clone())
            .collect()
    }
}

/// The evidence, indexed.
struct Look<'a> {
    original: &'a EarlierInspection,
    maps: BTreeMap<String, &'a DiffMap>,
    files: Files<'a>,
    changed: &'a [ChangedFile],
    texts: ChangedTexts<'a>,
    evidence: &'a Evidence,
    not_completed: BTreeSet<String>,
}

impl Look<'_> {
    /// The direct answer for one place, when it is about the final commit and was given by a
    /// check that may answer for this row. `true` beside it: it quotes code that is not there, so
    /// it says nothing.
    fn answer(
        &self,
        row: &DeliveredRow,
        place: usize,
        target: &Target,
    ) -> Option<(DirectAnswer, bool)> {
        let repo = &row.places.get(place)?.repo;
        let commit = &self.original.pair(repo)?.to;
        let given = self.evidence.answers.iter().filter(|a| {
            a.row == row.id
                && a.place == place
                && a.commit == *commit
                && (a.by == CheckedBy::Question || row.producer == Producer::TokenFree)
        });
        let mut answer = given.clone().next()?.clone();
        // Of a removed file there is no code to quote. An answer that still finds the problem
        // counts all the same: it speaks against a fix.
        let still = given.clone().find(|a| a.verdict == Verdict::StillPresent);
        if let (Target::FileRemoved, Some(still)) = (target, still) {
            return Some((still.clone(), false));
        }
        // Two answers that differ are no answer.
        if given.clone().any(|other| other.verdict != answer.verdict) {
            answer.verdict = Verdict::CannotTell;
        }
        // Of several, the one that leaves the old code the least gone.
        let marks = || {
            let asked = given.clone().filter(|a| a.by == CheckedBy::Question);
            asked.map(|a| a.old_code_unchanged)
        };
        if marks().any(|mark| mark.is_none()) {
            answer.old_code_unchanged = None;
        }
        if marks().any(|mark| mark == Some(true)) {
            answer.old_code_unchanged = Some(true);
        }
        // "Cannot tell" quotes nothing and claims nothing.
        let needs_none =
            answer.by == CheckedBy::SameCheckAgain || answer.verdict == Verdict::CannotTell;
        let quoted = needs_none || {
            let quote = code_key(&answer.quote);
            let text = target
                .place()
                .and_then(|(path, _)| self.files.get(repo, path))
                .and_then(|f| f.text.as_deref());
            // A bracket is in every file, so a short quote proves nothing.
            quote.chars().count() >= SHORTEST_CODE
                && text.is_some_and(|text| code_key(text).contains(&quote))
        };
        if !quoted {
            answer.verdict = Verdict::CannotTell;
        }
        Some((answer, !quoted))
    }

    fn place(
        &self,
        want: &Wanted,
        found: &Found,
        answer: Option<(DirectAnswer, bool)>,
        after: &After,
    ) -> PlaceStatus {
        let repo = &want.place.repo;
        let at = |r: &usize| {
            let place = after.reported[*r].place;
            At {
                repo: place.repo.clone(),
                path: place.path.clone(),
                line: place.line,
            }
        };
        let read = want
            .target
            .place()
            .map(|(path, _)| self.files.read(repo, path));
        let seen = Seen {
            read,
            bad_quote: answer.as_ref().is_some_and(|(_, bad)| *bad),
            answer: answer.map(|(a, _)| a),
            code_unchanged: self.code_unchanged(want),
        };
        let verdict = seen.answer.as_ref().map(|a| a.verdict);
        let gone = verdict == Some(Verdict::NoLongerPresent);

        let outcome = if let Some(here) = &found.here {
            if gone {
                PlaceOutcome::NotConfirmed {
                    reasons: self.doubts(want, found, &seen, after),
                }
            } else {
                PlaceOutcome::Open {
                    now_at: vec![at(here)],
                }
            }
        } else if let (Some(Verdict::StillPresent), Some((path, line))) =
            (verdict, want.target.place())
        {
            PlaceOutcome::Open {
                now_at: vec![At {
                    repo: repo.clone(),
                    path: path.to_string(),
                    line,
                }],
            }
        } else if !found.elsewhere.is_empty() {
            PlaceOutcome::Open {
                now_at: found.elsewhere.iter().map(at).collect(),
            }
        } else {
            let reasons = self.doubts(want, found, &seen, after);
            if !reasons.is_empty() {
                PlaceOutcome::NotConfirmed { reasons }
            } else if want.target == Target::FileRemoved {
                PlaceOutcome::FileRemoved
            } else {
                PlaceOutcome::Gone
            }
        };
        PlaceStatus {
            row: want.row.id.clone(),
            original: At {
                repo: repo.clone(),
                path: want.place.path.clone(),
                line: want.place.line,
            },
            code: want.place.code.clone(),
            outcome,
            read,
            answer: seen.answer,
            code_unchanged: seen.code_unchanged,
            reported: found
                .here
                .iter()
                .chain(&found.elsewhere)
                .map(|&r| NewProblem {
                    matched: Some(want.row.severity.counted()),
                    ..self.new_problem(&after.reported[r], None)
                })
                .collect(),
        }
    }

    /// Whether nothing within reach of the place changed. A place with no line stands for its
    /// file.
    fn code_unchanged(&self, want: &Wanted) -> bool {
        let Some(map) = self.maps.get(&repo_key(&want.place.repo)) else {
            return false;
        };
        let place = want.place;
        if place.line > 0 {
            return map.place_changed(&place.path, place.line, WINDOW) == Ok(false);
        }
        let now = want.target.place();
        now.is_some_and(|(path, _)| !map.changed_paths().contains(path))
    }

    /// Which of the place's rules, its own and the others its row stands for, the later inspection
    /// did not check as the original one did.
    fn rule_doubts(&self, want: &Wanted) -> Vec<Why> {
        std::iter::once(&want.place.rule_id)
            .chain(&want.row.also_rules)
            .filter_map(|id| {
                let rule = id.clone();
                if !self.evidence.rules.has_unchanged(id, self.original) {
                    Some(Why::RuleChanged { rule })
                } else if self.not_completed.contains(id) {
                    Some(Why::RuleNotCompleted { rule })
                } else {
                    None
                }
            })
            .collect()
    }

    /// Everything that keeps a place from being fixed where nothing shows that it is open. Empty:
    /// nothing does. All of it and never only the first: the owner reads every one before the
    /// place is called fixed, and a confirmation or correction holds for exactly these.
    fn doubts(&self, want: &Wanted, found: &Found, seen: &Seen, after: &After) -> Vec<Why> {
        let removed = want.target == Target::FileRemoved;
        let verdict = seen.answer.as_ref().map(|a| a.verdict);
        let mut out = Vec::new();
        if found.unclear {
            out.push(Why::CannotTellWhichMoved);
        }
        out.extend(self.rule_doubts(want));
        if found.here.is_some() {
            out.push(Why::Contradicted);
        }
        if want.target == Target::Unknown {
            out.push(Why::NotFollowed);
        } else if removed {
            if verdict == Some(Verdict::StillPresent) {
                out.push(Why::FileRemovedStillPresent);
            }
            let read = |f: &ChangedFile| matches!(f.read, FileRead::InFull | FileRead::NotCode);
            if !self.changed.iter().all(read) {
                out.push(Why::FileRemovedRestNotRead);
            }
        } else {
            let unread = match seen.read {
                read if read_enough(read, seen.answer.as_ref()) => false,
                Some(FileRead::InPart) => {
                    out.push(Why::ReadInPart);
                    false
                }
                _ => {
                    out.push(Why::NotRead);
                    true
                }
            };
            match verdict {
                Some(Verdict::NoLongerPresent) => {
                    let mark = old_code(seen);
                    if seen.code_unchanged || mark == Some(true) || quotes_the_old_code(want, seen)
                    {
                        out.push(Why::CodeUnchanged);
                    } else if mark.is_none() {
                        out.push(Why::OldCodeNotKnown);
                    }
                }
                // Of a file nobody read there is no answer to speak of. That is one gap, not two.
                _ if unread => {}
                Some(_) if seen.bad_quote => out.push(Why::QuoteNotFound),
                Some(_) => out.push(Why::CannotTell),
                None => out.push(Why::NotChecked),
            }
        }
        out.extend(self.moved_unreported(want, seen, after));
        let mut once: Vec<Why> = Vec::new();
        for why in out {
            if !once.contains(&why) {
                once.push(why);
            }
        }
        once
    }

    /// Where else in the changed code the fault may be, although nothing was reported for it
    /// there: each copy of its code, each line of it that moved and each new report of its rule.
    fn moved_unreported(&self, want: &Wanted, seen: &Seen, after: &After) -> Vec<Why> {
        let removed = want.target == Target::FileRemoved;
        let mut out = Vec::new();
        let long_enough = is_long(&want.place.code);
        // Its code is searched in every changed file of every repository, also in its own. Short
        // code says nothing about another file, but the line can still have moved in its own.
        let own = want
            .target
            .place()
            .map(|(path, _)| (want.place.repo.as_str(), path));
        let mut copies = Vec::new();
        if long_enough || own.is_some() {
            let only = own.filter(|_| !long_enough);
            let code = dense(&want.place.code);
            copies = self.texts.with_code(&code, &after.known(want, &code), only);
            out.extend(copies.iter().map(|copy| Why::SameCodeIn {
                path: shown(&copy.file.repo, &copy.file.path, want),
                line: copy.first,
            }));
            let unread = own.filter(|_| seen.read == Some(FileRead::NotRead));
            if !code.is_empty() && !self.texts.complete(only, unread) {
                out.push(Why::NotSearched);
            }
        }
        let lines = self.lines_moved(want, after);
        let apart = |line: &&Copy| !copies.iter().any(|copy| copy.covers(line.file, line.first));
        out.extend(lines.iter().filter(apart).map(|line| Why::OneLineIn {
            path: shown(&line.file.repo, &line.file.path, want),
            line: line.first,
        }));
        // Written another way, the code is found by no search. A new report of the same rule in
        // the changed code, or one that names no file, can be the old problem in other words.
        for new in after.new.iter().filter(|new| same_rule(want, new)) {
            let line = new.place.line;
            if new.place.path.trim().is_empty() {
                out.push(Why::SameRuleNoFile);
            } else if self.has_changed(&new.place.repo, &new.place.path) {
                let path = shown(&new.place.repo, &new.place.path, want);
                out.push(if removed {
                    Why::FileRemovedSameRule { path, line }
                } else {
                    Why::SameRuleIn { path, line }
                });
            }
        }
        if removed && !long_enough {
            out.push(Why::FileRemovedShortCode);
        }
        out
    }

    /// The new places of single lines of a quote of several: lines that are no longer near their
    /// old place and are in the changed code elsewhere.
    fn lines_moved(&self, want: &Wanted, after: &After) -> Vec<Copy<'_>> {
        let lines: Vec<&str> = want.place.code.lines().collect();
        if lines.len() < 2 {
            return Vec::new();
        }
        let stayed = |line: &str| {
            want.target.place().is_some_and(|(path, at)| {
                let file = (want.place.repo.as_str(), path);
                self.texts.is_near(line, file, at, WINDOW + lines.len())
            })
        };
        lines
            .iter()
            .filter(|line| is_long(line))
            .map(|line| dense(line))
            .filter(|line| !stayed(line))
            .flat_map(|line| self.texts.with_code(&line, &after.known(want, &line), None))
            .collect()
    }

    fn has_changed(&self, repo: &str, path: &str) -> bool {
        self.changed
            .iter()
            .any(|f| repo_key(&f.repo) == repo_key(repo) && f.path == path)
    }

    fn problem(
        &self,
        head: &DeliveredRow,
        carried: &[&DeliveredRow],
        places: Vec<PlaceStatus>,
    ) -> ProblemStatus {
        let rows: Vec<&RowId> = std::iter::once(&head.id)
            .chain(carried.iter().map(|r| &r.id))
            .collect();
        let recorded: Option<Vec<&RecordedFix>> = self
            .evidence
            .fixes
            .as_ref()
            .map(|fixes| fixes.iter().filter(|f| rows.contains(&&f.row)).collect());
        let was_fixed = recorded
            .iter()
            .flatten()
            .any(|f| f.claim == RecordClaim::FixedAndMerged);
        let status = of_places(&places, was_fixed);
        let disagrees = recorded.as_ref().and_then(|fixes| {
            if fixes.is_empty() {
                return Some("The fix record does not name this problem.".to_string());
            }
            fixes
                .iter()
                .find(|f| !agrees(f.claim, status.as_reinspection()))
                .map(|f| held_sentence(&f.line, status.as_reinspection()))
        });
        let fix = recorded
            .iter()
            .flatten()
            .find(|f| f.row == head.id)
            .or_else(|| recorded.iter().flatten().next())
            .map(|f| (*f).clone());
        ProblemStatus {
            row: head.id.clone(),
            list: head.list,
            severity: head.severity.counted(),
            rule_id: head
                .own_place()
                .map(|p| p.rule_id.clone())
                .unwrap_or_default(),
            headline: head.headline.clone(),
            status,
            places,
            decision: open_decision(head, carried),
            fix,
            disagrees,
        }
    }

    fn new_problem(&self, new: &Reported, copy_of: Option<RowId>) -> NewProblem {
        let place = new.place;
        NewProblem {
            row: new.row.id.clone(),
            severity: new.row.severity.counted(),
            rule_id: place.rule_id.clone(),
            headline: new.row.headline.clone(),
            at: At {
                repo: place.repo.clone(),
                path: place.path.clone(),
                line: place.line,
            },
            in_changed_file: self.has_changed(&place.repo, &place.path),
            copy_of,
            matched: None,
        }
    }

    /// The problems behind the reports `new`, each row once.
    fn new_problems(&self, wanted: &[Wanted], new: &[&Reported]) -> Vec<NewProblem> {
        let mut seen = BTreeSet::new();
        let new: Vec<&&Reported> = new.iter().filter(|new| seen.insert(&new.row.id)).collect();
        new.iter()
            // Two rows at one place are one problem, counted under the row that heads it.
            .filter(|n| {
                n.row
                    .carried_by
                    .as_ref()
                    .is_none_or(|head| !new.iter().any(|other| other.row.id == *head))
            })
            .map(|new| {
                let copy_of = wanted.iter().find(|w| is_copy(w, new));
                self.new_problem(new, copy_of.map(|w| w.row.id.clone()))
            })
            .collect()
    }
}

/// What was seen of one place at the final commit.
struct Seen {
    read: Option<FileRead>,
    answer: Option<DirectAnswer>,
    bad_quote: bool,
    code_unchanged: bool,
}

/// Whether `code` is long enough to be found again.
fn is_long(code: &str) -> bool {
    code_key(code).chars().count() >= SHORTEST_CODE
}

/// Whether the old code still stands at its place, as the direct check marked it. `None`: nobody
/// can say, which is never read as "no". A check that ran again needs no mark.
fn old_code(seen: &Seen) -> Option<bool> {
    let answer = seen.answer.as_ref()?;
    match answer.by {
        CheckedBy::Question => answer.old_code_unchanged,
        CheckedBy::SameCheckAgain => Some(false),
    }
}

/// Whether the old line is still there, whatever changed around it, and the answer quotes no other
/// code than the original report did. Such an answer shows no fix. One that quotes a guard above
/// the line does.
fn quotes_the_old_code(want: &Wanted, seen: &Seen) -> bool {
    let kept = matches!(&want.target, Target::At { line: Some(_), .. });
    let old = dense(&want.place.code);
    let quote = seen
        .answer
        .as_ref()
        .map(|a| dense(&masked(&a.quote)))
        .unwrap_or_default();
    kept && !old.is_empty() && !quote.is_empty() && (quote.contains(&old) || old.contains(&quote))
}

/// `path` for a sentence about `want`, with its repository when that is another one.
fn shown(repo: &str, path: &str, want: &Wanted) -> String {
    if repo_key(repo) == repo_key(&want.place.repo) {
        path.to_string()
    } else {
        format!("{repo} {path}")
    }
}

/// The client's decision on a problem: not fixing it was agreed only when every row at the place
/// says so.
fn open_decision(head: &DeliveredRow, carried: &[&DeliveredRow]) -> Option<DeliveredDecision> {
    let agreed = |row: &DeliveredRow| {
        row.decision
            .as_ref()
            .is_some_and(DeliveredDecision::agreed_not_to_fix)
    };
    let row = std::iter::once(head)
        .chain(carried.iter().copied())
        .find(|row| !agreed(row))
        .unwrap_or(head);
    row.decision.clone()
}

/// The status of a problem from its places. See the module docs.
fn of_places(places: &[PlaceStatus], was_fixed: bool) -> FixStatus {
    let open = |p: &PlaceStatus| matches!(p.outcome, PlaceOutcome::Open { .. });
    if places.iter().any(open) {
        return if was_fixed {
            FixStatus::Regressed
        } else if only_in_other_files(places) {
            FixStatus::Moved
        } else {
            FixStatus::StillOpen
        };
    }
    let fixed = !places.is_empty()
        && places
            .iter()
            .all(|p| matches!(p.outcome, PlaceOutcome::Gone | PlaceOutcome::FileRemoved));
    if fixed {
        FixStatus::Fixed
    } else {
        FixStatus::NotConfirmed
    }
}
