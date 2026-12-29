//! The statuses on a real repository: the made-up shop of
//! [`crate::test_support::reinspection_fixture`], with its real commits, the real map between
//! them and the scripted finder and direct answers.

use std::collections::BTreeMap;
use std::time::Duration;

use camerata_api_types::limits::Limits;

use super::bounded_map::diff_map_within;
use super::evidence::{CheckedBy, DirectAnswer, FileRead, FinalFile, Verdict};
use super::fixture::{row, Case, REPO};
use super::statuses::{verify, FixStatus, Why};
use crate::reinspection::delivered::{DeliveredRow, Producer, RowId, Severity};
use crate::reinspection::earlier::CommitId;
use crate::test_support::reinspection_fixture::{
    build_acme_shop, git, CaseKind, DirectVerdict, FixtureCommit, FixtureProblem, ProblemSource,
};

fn delivered(at: FixtureCommit, name: String, problem: &FixtureProblem) -> Option<DeliveredRow> {
    let place = problem.at(at)?;
    let severity = match problem.severity.as_str() {
        "critical" => Severity::Critical,
        "high" => Severity::High,
        "medium" => Severity::Medium,
        _ => Severity::Low,
    };
    let mut row = row(
        &name,
        severity,
        problem.rule,
        (place.path, place.line),
        place.code,
    );
    if problem.source == ProblemSource::DependencyAudit {
        row.producer = Producer::TokenFree;
    }
    Some(row)
}

#[tokio::test]
#[allow(clippy::disallowed_methods)] // Reviewed: a made-up repository, so no project and no saved limits (#673).
async fn every_case_of_the_sample_repository_gets_its_status() {
    let shop = build_acme_shop();
    let (from, to) = (FixtureCommit::Inspected, FixtureCommit::Fixed);
    let sha = |at| CommitId::new(shop.commits.id(at)).expect("a commit");
    let mut case = Case::new();
    case.original.repos[0].from = sha(from);
    case.original.repos[0].to = sha(to);
    for (i, problem) in shop.problems.iter().enumerate() {
        case.delivered
            .rows
            .extend(delivered(from, format!("p{i}"), problem));
        case.evidence
            .found
            .extend(delivered(to, format!("n{i}"), problem));
    }
    // Every file of the final commit was read in full.
    let list = git(
        shop.repo(),
        None,
        &["ls-tree", "-r", "--name-only", sha(to).as_str()],
    );
    for path in list.lines() {
        let text = git(
            shop.repo(),
            None,
            &["show", &format!("{}:{path}", sha(to).as_str())],
        );
        case.evidence.files.push(FinalFile {
            repo: REPO.to_string(),
            path: path.to_string(),
            read: FileRead::InFull,
            text: Some(text),
        });
    }
    for (problem, answer) in shop.direct_answers(to) {
        let i = shop.problems.iter().position(|p| p == problem).expect("it");
        case.evidence.answers.push(DirectAnswer {
            row: RowId(format!("p{i}")),
            place: 0,
            commit: sha(to),
            by: CheckedBy::Question,
            verdict: match answer.verdict {
                DirectVerdict::StillPresent => Verdict::StillPresent,
                DirectVerdict::NoLongerPresent => Verdict::NoLongerPresent,
                DirectVerdict::CannotTell => Verdict::CannotTell,
            },
            quote: answer.quote.to_string(),
            says: answer.says.to_string(),
            old_code_unchanged: Some(false),
        });
    }

    let map = diff_map_within(
        shop.repo(),
        &case.original.repos[0],
        &Limits::defaults(),
        Duration::from_secs(60),
    )
    .await
    .expect("the map");
    let maps = BTreeMap::from([(REPO.to_string(), map)]);
    let seen = verify(&case.original, &case.delivered, &maps, &case.evidence).expect("verified");

    let of = |kind: CaseKind| -> Vec<(FixStatus, Vec<Why>)> {
        let mut out = Vec::new();
        for (i, problem) in shop.problems.iter().enumerate() {
            let row = seen.problems.iter().find(|p| p.row.0 == format!("p{i}"));
            if problem.case == kind {
                out.extend(row.map(|p| {
                    (
                        p.status,
                        p.reasons()
                            .into_iter()
                            .map(|(_, why)| why.clone())
                            .collect(),
                    )
                }));
            }
        }
        out
    };
    use CaseKind as K;
    use FixStatus as S;
    for (kind, status) in [
        (K::FixedInPlace, S::Fixed),
        (K::Untouched, S::StillOpen),
        (K::LineMoved, S::StillOpen),
        (K::Renamed, S::Moved),
        (K::RenamedAndEdited, S::Moved),
        (K::MovedToAnotherFile, S::Moved),
        (K::RewrittenStillBad, S::StillOpen),
        (K::NoLine, S::StillOpen),
    ] {
        let given = of(kind);
        assert!(!given.is_empty(), "{kind:?} is in the sample");
        assert!(
            given.iter().all(|(s, _)| *s == status),
            "{kind:?}: {given:?}"
        );
    }
    // The file is gone, and a changed file has a new problem of the same rule. That can be the old
    // one in other words, so the owner settles it.
    assert_eq!(
        of(K::FileDeleted),
        [(
            S::NotConfirmed,
            vec![Why::FileRemovedSameRule {
                path: "src/cart/checkout.ts".to_string(),
                line: 6,
            }]
        )]
    );
    // The fix is in another file. The answer could not tell, so nothing says that it is fixed.
    assert_eq!(
        of(K::FixedInAnotherFile),
        [(S::NotConfirmed, vec![Why::CannotTell])]
    );
    // Nobody asked about these: the sample expects "fixed" from silence, and #394 forbids it.
    assert_eq!(
        of(K::DependencyBump),
        [(S::NotConfirmed, vec![Why::NotChecked])]
    );
    // Of two same lines one is left. Which one was fixed needs its own check.
    let twins: Vec<FixStatus> = of(K::IdenticalLines).into_iter().map(|(s, _)| s).collect();
    assert_eq!(twins, [S::NotConfirmed, S::StillOpen]);

    // What is new is what the sample brings in as new, and nothing that only moved.
    let new: Vec<CaseKind> = seen
        .new_problems
        .iter()
        .map(|n| {
            let i: usize = n.row.0[1..].parse().expect("its number");
            shop.problems[i].case
        })
        .collect();
    assert!(new.contains(&K::NewInChangedCode), "{new:?}");
    assert!(
        new.iter()
            .all(|k| matches!(k, K::NewInChangedCode | K::NewInUnchangedFile)),
        "{new:?}"
    );
    let missed = seen.new_problems.iter().find(|n| !n.in_changed_file);
    assert!(missed.is_some(), "one is in a file that did not change");
}
