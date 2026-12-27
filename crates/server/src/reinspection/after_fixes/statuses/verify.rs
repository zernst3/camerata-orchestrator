//! How the statuses are found: from the frozen rows, the changes between the two commits and the
//! evidence.

use std::collections::BTreeMap;

use super::super::evidence::{
    repo_key, CheckedBy, DirectAnswer, Evidence, FileRead, Files, RecordedFix, Verdict,
};
use super::super::matching::{code_key, is_copy, matches, Found, Reported, Target, Wanted};
use super::super::matching::{SHORTEST_CODE, WINDOW};
use super::{
    At, ChangedFile, FixStatus, NewProblem, PlaceOutcome, PlaceStatus, ProblemStatus, Verification,
    Why,
};
use crate::fix_record_agreement::{agrees, held_sentence, RecordClaim};
use crate::reinspection::delivered::{
    DeliveredDecision, DeliveredRow, DeliveredRows, Producer, RowId,
};
use crate::reinspection::diff_map::DiffMap;
use crate::reinspection::earlier::{EarlierInspection, LinkPurpose};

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
    let look = Look {
        original,
        maps,
        files: Files::new(&evidence.files),
        changed: &changed,
        evidence,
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
                wanted.push(Wanted {
                    row,
                    place,
                    target,
                    still_there: matches!(&answer, Some((a, _)) if a.verdict == Verdict::StillPresent),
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

    let mut places: Vec<Vec<PlaceStatus>> = vec![Vec::new(); problems.len()];
    for ((want, found), (p, answer)) in wanted.iter().zip(&found).zip(of) {
        places[p].push(look.place(want, found, answer, &reported));
    }
    let statuses = problems
        .iter()
        .zip(places)
        .map(|((head, carried), places)| look.problem(head, carried, places))
        .collect();
    Ok(Verification {
        original: original.clone(),
        inspected_at: evidence.inspected_at.clone(),
        problems: statuses,
        new_problems: look.new_problems(&wanted, &found, &reported),
        rules: evidence.rules.clone(),
        has_fix_record: evidence.fixes.is_some(),
        changed,
    })
}

/// The evidence, indexed.
struct Look<'a> {
    original: &'a EarlierInspection,
    maps: BTreeMap<String, &'a DiffMap>,
    files: Files<'a>,
    changed: &'a [ChangedFile],
    evidence: &'a Evidence,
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
        let mut given = self.evidence.answers.iter().filter(|a| {
            a.row == row.id
                && a.place == place
                && a.commit == *commit
                && (a.by == CheckedBy::Question || row.producer == Producer::TokenFree)
        });
        let mut answer = given.next()?.clone();
        // Two answers that differ are no answer.
        if given.any(|other| other.verdict != answer.verdict) {
            answer.verdict = Verdict::CannotTell;
        }
        let quoted = answer.by == CheckedBy::SameCheckAgain || {
            let quote = code_key(&answer.quote);
            let text = target
                .place()
                .and_then(|(path, _)| self.files.get(repo, path))
                .and_then(|f| f.text.as_deref());
            !quote.is_empty() && text.is_some_and(|text| code_key(text).contains(&quote))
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
        reported: &[Reported],
    ) -> PlaceStatus {
        let repo = &want.place.repo;
        let at = |r: &usize| {
            let place = reported[*r].place;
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
        let bad_quote = answer.as_ref().is_some_and(|(_, bad)| *bad);
        let answer = answer.map(|(a, _)| a);
        let verdict = answer.as_ref().map(|a| a.verdict);
        let gone = verdict == Some(Verdict::NoLongerPresent);

        let outcome = if let Some(here) = &found.here {
            if gone {
                PlaceOutcome::NotConfirmed(Why::Contradicted)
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
            match self.doubt(want, found, read, verdict, bad_quote) {
                Some(why) => PlaceOutcome::NotConfirmed(why),
                None if want.target == Target::FileRemoved => PlaceOutcome::FileRemoved,
                None => PlaceOutcome::Gone,
            }
        };
        let map = self.maps.get(&repo_key(repo));
        let touched =
            map.map(|m| m.place_changed(&want.place.path, want.place.line.max(1), WINDOW));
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
            answer,
            code_unchanged: matches!(touched, Some(Ok(false))),
            reported: found
                .here
                .iter()
                .chain(&found.elsewhere)
                .map(|&r| NewProblem {
                    matched: Some(want.row.severity.counted()),
                    ..self.new_problem(&reported[r], None)
                })
                .collect(),
        }
    }

    /// What keeps a place where nothing was reported from being fixed. `None`: nothing does.
    fn doubt(
        &self,
        want: &Wanted,
        found: &Found,
        read: Option<FileRead>,
        verdict: Option<Verdict>,
        bad_quote: bool,
    ) -> Option<Why> {
        if found.unclear {
            return Some(Why::CannotTellWhichMoved);
        }
        if want.target == Target::Unknown {
            return Some(Why::NotFollowed);
        }
        let rule = &want.place.rule_id;
        if !self.evidence.rules.has_unchanged(rule, self.original) {
            return Some(Why::RuleChanged { rule: rule.clone() });
        }
        if want.target == Target::FileRemoved {
            let mut others = self.changed.iter().filter(|f| self.same_repo(f, want));
            if others.any(|f| !matches!(f.read, FileRead::InFull | FileRead::NotCode)) {
                return Some(Why::FileRemovedRestNotRead);
            }
        } else {
            match read {
                Some(FileRead::InFull) => {}
                Some(FileRead::InPart) => return Some(Why::ReadInPart),
                Some(FileRead::NotRead | FileRead::NotCode) | None => return Some(Why::NotRead),
            }
            match verdict {
                Some(Verdict::NoLongerPresent) => {}
                Some(_) if bad_quote => return Some(Why::QuoteNotFound),
                Some(_) => return Some(Why::CannotTell),
                None => return Some(Why::NotChecked),
            }
        }
        self.same_code_in(want).map(|path| Why::SameCodeIn { path })
    }

    fn same_repo(&self, file: &ChangedFile, want: &Wanted) -> bool {
        repo_key(&file.repo) == repo_key(&want.place.repo)
    }

    /// Another changed file that has the quoted code: it may have been moved there unreported.
    fn same_code_in(&self, want: &Wanted) -> Option<String> {
        let code = code_key(&want.place.code);
        if code.chars().count() < SHORTEST_CODE {
            return None;
        }
        let own = want.target.place().map(|(path, _)| path);
        self.changed
            .iter()
            .filter(|f| self.same_repo(f, want) && own != Some(f.path.as_str()))
            .find(|f| {
                self.files
                    .get(&f.repo, &f.path)
                    .and_then(|file| file.text.as_deref())
                    .is_some_and(|text| code_key(text).contains(&code))
            })
            .map(|f| f.path.clone())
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
            in_changed_file: self
                .changed
                .iter()
                .any(|f| repo_key(&f.repo) == repo_key(&place.repo) && f.path == place.path),
            copy_of,
            matched: None,
        }
    }

    /// What was reported and is no delivered problem. A row that was matched can still name a
    /// place that no delivered row had, for example a copy: that place counts as new.
    fn new_problems(
        &self,
        wanted: &[Wanted],
        found: &[Found],
        reported: &[Reported],
    ) -> Vec<NewProblem> {
        let matched: Vec<&Reported> = found
            .iter()
            .flat_map(|f| f.here.iter().chain(&f.elsewhere))
            .map(|&r| &reported[r])
            .collect();
        let known = |new: &Reported| {
            matched.iter().any(|m| {
                m.row.id == new.row.id
                    && repo_key(&m.place.repo) == repo_key(&new.place.repo)
                    && m.place.path == new.place.path
                    && m.place.line.abs_diff(new.place.line) <= WINDOW
            })
        };
        let mut seen = std::collections::BTreeSet::new();
        let new: Vec<&Reported> = reported
            .iter()
            .filter(|new| !known(new) && seen.insert(&new.row.id))
            .collect();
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
    let mut open = places
        .iter()
        .filter_map(|p| match &p.outcome {
            PlaceOutcome::Open { now_at } => Some((p, now_at)),
            _ => None,
        })
        .peekable();
    if open.peek().is_some() {
        if was_fixed {
            return FixStatus::Regressed;
        }
        let moved = open.all(|(p, now_at)| {
            now_at.iter().all(|at| {
                at.path != p.original.path || repo_key(&at.repo) != repo_key(&p.original.repo)
            })
        });
        return if moved {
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
