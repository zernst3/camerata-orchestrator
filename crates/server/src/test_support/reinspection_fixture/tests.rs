//! The fixture's own smoke tests. The repository has the history the manifest claims and every case
//! exists once. The scripted replies parse. Nothing secret-shaped or real is in it.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::*;

fn show(shop: &AcmeShop, at: FixtureCommit, path: &str) -> String {
    git(
        shop.repo(),
        None,
        &["show", &format!("{}:{path}", shop.commits.id(at))],
    )
}

fn files_at(shop: &AcmeShop, at: FixtureCommit) -> Vec<String> {
    git(
        shop.repo(),
        None,
        &["ls-tree", "-r", "--name-only", shop.commits.id(at)],
    )
    .lines()
    .map(str::to_string)
    .collect()
}

fn is_full_sha(id: &str) -> bool {
    id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[test]
fn the_helper_builds_three_commits_oldest_first_in_a_temp_folder() {
    let shop = build_acme_shop();
    let ids: Vec<&str> = FixtureCommit::ALL
        .iter()
        .map(|at| shop.commits.id(*at))
        .collect();
    assert!(ids.iter().all(|id| is_full_sha(id)), "{ids:?}");
    let distinct: HashSet<&&str> = ids.iter().collect();
    assert_eq!(distinct.len(), 3, "{ids:?}");
    let history = git(shop.repo(), None, &["rev-list", "--reverse", "HEAD"]);
    assert_eq!(history.lines().collect::<Vec<_>>(), ids);
    assert!(
        !shop.repo().starts_with(env!("CARGO_MANIFEST_DIR")),
        "the repository is built outside the source tree: {}",
        shop.repo().display()
    );
    // A month between the fix and the later commit.
    let dates = git(shop.repo(), None, &["log", "--reverse", "--format=%cs"]);
    assert_eq!(
        dates.lines().collect::<Vec<_>>(),
        ["2026-11-02", "2026-11-20", "2026-12-21"]
    );
}

#[test]
fn dropping_the_fixture_removes_its_folder() {
    let shop = build_acme_shop();
    let repo = shop.repo().to_path_buf();
    assert!(repo.join(".git").is_dir());
    drop(shop);
    assert!(!repo.exists());
}

#[test]
fn every_case_exists_once_and_is_named_in_the_manifest() {
    let shop = build_acme_shop();
    for kind in CaseKind::ALL {
        let want = if kind == CaseKind::IdenticalLines {
            2
        } else {
            1
        };
        assert_eq!(shop.case(kind).len(), want, "{kind:?}");
    }
    assert_eq!(shop.problems.len(), CaseKind::ALL.len() + 1);
}

#[test]
fn every_reported_place_holds_its_code_at_that_commit() {
    let shop = build_acme_shop();
    let mut checked = 0;
    for p in &shop.problems {
        for at in FixtureCommit::ALL {
            let Some(place) = p.at(at) else { continue };
            let text = show(&shop, at, place.path);
            if place.line == 0 {
                assert!(place.code.is_empty(), "{:?} at {at:?}", p.case);
                checked += 1;
                continue;
            }
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(
                lines.get(place.line - 1).map(|l| l.trim()),
                Some(place.code),
                "{:?} at {at:?}: {}:{}",
                p.case,
                place.path,
                place.line
            );
            let copies = lines.iter().filter(|l| l.trim() == place.code).count();
            let want = if p.case == CaseKind::IdenticalLines && at == FixtureCommit::Inspected {
                2
            } else {
                1
            };
            assert_eq!(copies, want, "{:?} at {at:?}: copies of the line", p.case);
            checked += 1;
        }
    }
    assert!(checked >= 30, "only {checked} places checked");
}

#[test]
fn the_diff_from_the_inspected_to_the_fixed_commit_has_the_rename_the_deletion_and_the_edit() {
    let shop = build_acme_shop();
    let diff = git(
        shop.repo(),
        None,
        &[
            "diff",
            "-M",
            "--name-status",
            &shop.commits.inspected,
            &shop.commits.fixed,
        ],
    );
    let rows: Vec<Vec<&str>> = diff.lines().map(|l| l.split('\t').collect()).collect();
    let row = |path: &str| rows.iter().find(|r| r[1..].contains(&path)).cloned();

    assert_eq!(
        row("src/util/log.ts"),
        Some(vec!["R100", "src/util/log.ts", "src/lib/logging.ts"]),
        "{diff}"
    );
    let renamed_and_edited = row("src/payments/refund.ts").expect("the refund file is in the diff");
    assert!(
        renamed_and_edited[0].starts_with('R') && renamed_and_edited[0] != "R100",
        "{diff}"
    );
    assert_eq!(renamed_and_edited[2], "src/billing/refund.ts");
    assert_eq!(
        row("src/legacy/coupons.ts"),
        Some(vec!["D", "src/legacy/coupons.ts"])
    );
    assert_eq!(
        row("src/orders/lookup.ts"),
        Some(vec!["M", "src/orders/lookup.ts"])
    );
    assert_eq!(
        row("src/http/errors.ts"),
        Some(vec!["A", "src/http/errors.ts"])
    );
    for unchanged in [
        "src/admin/report.ts",
        "src/routes/account.ts",
        "src/server.ts",
    ] {
        assert_eq!(row(unchanged), None, "{unchanged} does not change: {diff}");
    }
}

#[test]
fn each_case_has_the_shape_its_name_promises() {
    use FixtureCommit::{Fixed, Inspected, Later};
    let shop = build_acme_shop();
    let one = |kind| shop.case(kind)[0];
    let path = |p: &FixtureProblem, at| p.at(at).map(|place| place.path);
    let line = |p: &FixtureProblem, at| p.at(at).map(|place| place.line);

    let fixed = one(CaseKind::FixedInPlace);
    assert!(fixed.at(Inspected).is_some() && fixed.at(Fixed).is_none());
    let untouched = one(CaseKind::Untouched);
    assert_eq!(untouched.at(Inspected), untouched.at(Fixed));
    assert_eq!(untouched.at(Fixed), untouched.at(Later));

    let moved_line = one(CaseKind::LineMoved);
    assert_eq!(path(moved_line, Inspected), path(moved_line, Fixed));
    assert!(line(moved_line, Fixed) > line(moved_line, Inspected));

    for kind in [
        CaseKind::Renamed,
        CaseKind::RenamedAndEdited,
        CaseKind::MovedToAnotherFile,
    ] {
        let p = one(kind);
        assert_ne!(path(p, Inspected), path(p, Fixed), "{kind:?}");
        assert_eq!(
            p.at(Inspected).map(|x| x.code),
            p.at(Fixed).map(|x| x.code),
            "{kind:?}: the same code at the new path"
        );
    }
    // Code moved to another file: the old file is still there.
    let moved = one(CaseKind::MovedToAnotherFile);
    let old_path = path(moved, Inspected).expect("reported at commit 1");
    assert!(files_at(&shop, Fixed).iter().any(|f| f == old_path));

    let deleted = one(CaseKind::FileDeleted);
    let gone = path(deleted, Inspected).expect("reported at commit 1");
    assert!(!files_at(&shop, Fixed).iter().any(|f| f == gone));

    let rewritten = one(CaseKind::RewrittenStillBad);
    assert_eq!(path(rewritten, Inspected), path(rewritten, Fixed));
    assert_ne!(
        rewritten.at(Inspected).map(|x| x.code),
        rewritten.at(Fixed).map(|x| x.code)
    );

    // Fixed by another file: its own file is byte-identical and it is not reported again.
    let elsewhere = one(CaseKind::FixedInAnotherFile);
    let own = path(elsewhere, Inspected).expect("reported at commit 1");
    assert_eq!(show(&shop, Inspected, own), show(&shop, Fixed, own));
    assert!(elsewhere.at(Fixed).is_none());

    let new_changed = one(CaseKind::NewInChangedCode);
    let in_file = path(new_changed, Fixed).expect("reported at commit 2");
    assert!(new_changed.at(Inspected).is_none());
    assert_ne!(show(&shop, Inspected, in_file), show(&shop, Fixed, in_file));

    // Missed the first time: the line is already there in commit 1, in a file that never changes.
    let missed = one(CaseKind::NewInUnchangedFile);
    let place = missed.at(Fixed).expect("reported at commit 2");
    assert!(missed.at(Inspected).is_none());
    assert_eq!(
        show(&shop, Inspected, place.path),
        show(&shop, Fixed, place.path)
    );

    let returns = one(CaseKind::FixedThenReturns);
    assert!(returns.at(Inspected).is_some() && returns.at(Fixed).is_none());
    assert_eq!(returns.at(Later), returns.at(Inspected));

    let twins = shop.case(CaseKind::IdenticalLines);
    assert_eq!(
        twins[0].at(Inspected).map(|x| x.code),
        twins[1].at(Inspected).map(|x| x.code)
    );
    assert_eq!(path(twins[0], Inspected), path(twins[1], Inspected));
    assert!(twins[0].at(Fixed).is_none() && twins[1].at(Fixed).is_some());
    assert!(
        line(twins[1], Fixed) > line(twins[1], Inspected),
        "the fix of the first line adds lines above the second"
    );

    let no_line = one(CaseKind::NoLine);
    assert!(FixtureCommit::ALL
        .iter()
        .all(|at| no_line.at(*at).is_some_and(|x| x.line == 0)));

    let dep = one(CaseKind::DependencyBump);
    assert_eq!(dep.source, ProblemSource::DependencyAudit);
    assert_eq!(path(dep, Inspected), Some("package.json"));
    assert!(dep.at(Fixed).is_none());
}

#[test]
fn the_expected_statuses_are_pinned_for_both_re_inspections() {
    use ExpectedStatus::*;
    let shop = build_acme_shop();
    let tally = |pick: &dyn Fn(&FixtureProblem) -> Option<Expected>| {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for p in &shop.problems {
            let key = pick(p).map_or("none".to_string(), |e| format!("{:?}", e.status));
            *counts.entry(key).or_default() += 1;
        }
        counts
    };
    let want = |pairs: &[(ExpectedStatus, usize)], none: usize| {
        let mut m: BTreeMap<String, usize> =
            pairs.iter().map(|(s, n)| (format!("{s:?}"), *n)).collect();
        if none > 0 {
            m.insert("none".to_string(), none);
        }
        m
    };
    assert_eq!(
        tally(&|p| Some(p.after_fixes)),
        want(&[(Fixed, 5), (StillOpen, 6), (Moved, 3), (New, 2)], 0)
    );
    assert_eq!(
        tally(&|p| p.after_later),
        want(&[(StillOpen, 8), (NotReinspected, 2), (Returned, 1)], 5)
    );

    let held: Vec<(CaseKind, HoldReason, ExpectedStatus)> = shop
        .problems
        .iter()
        .filter_map(|p| {
            p.after_fixes
                .held
                .map(|h| (p.case, h.reason, h.owner_decides))
        })
        .collect();
    assert_eq!(
        held,
        [
            (
                CaseKind::FixedInAnotherFile,
                HoldReason::UnchangedNotReported,
                Fixed
            ),
            (CaseKind::NewInUnchangedFile, HoldReason::MissedBefore, New),
        ]
    );
    assert!(shop
        .problems
        .iter()
        .all(|p| p.after_later.is_none_or(|e| e.held.is_none())));
}

/// The manifest agrees with itself: a status never contradicts where the problem is reported.
#[test]
fn every_expected_status_agrees_with_where_the_problem_is_reported() {
    use FixtureCommit::{Fixed, Inspected, Later};
    let shop = build_acme_shop();
    assert!(!shop.problems.is_empty());
    for p in &shop.problems {
        let pairs = [
            (Inspected, Fixed, Some(p.after_fixes)),
            (Fixed, Later, p.after_later),
        ];
        for (from, to, expected) in pairs {
            let Some(e) = expected else {
                assert!(
                    p.at(from).is_none() && p.at(to).is_none(),
                    "{:?}: a row of {from:?} or {to:?} has a status",
                    p.case
                );
                continue;
            };
            let (was, is) = (p.at(from), p.at(to));
            match e.status {
                ExpectedStatus::New | ExpectedStatus::Returned => {
                    assert!(was.is_none() && is.is_some(), "{:?}", p.case);
                }
                ExpectedStatus::Moved => {
                    assert_ne!(was.map(|x| x.path), is.map(|x| x.path), "{:?}", p.case);
                }
                ExpectedStatus::Fixed => assert!(is.is_none(), "{:?}", p.case),
                ExpectedStatus::StillOpen if e.held.is_none() => {
                    assert!(was.is_some() && is.is_some(), "{:?}", p.case);
                }
                ExpectedStatus::StillOpen | ExpectedStatus::NotReinspected => {
                    assert!(was.is_some(), "{:?}", p.case);
                }
            }
        }
    }
}

#[test]
fn the_scripted_finder_reply_parses_into_the_rows_of_each_commit() {
    let shop = build_acme_shop();
    let adopted: HashSet<String> = shop.problems.iter().map(|p| p.rule.to_string()).collect();
    for at in FixtureCommit::ALL {
        let reply = shop.finder_reply(at).to_string();
        let (findings, proposed) =
            crate::ai_audit::parse_ai_findings("acme/acme-shop", &reply, &adopted);
        assert!(proposed.is_empty());
        let got: BTreeSet<(String, usize, String, String)> = findings
            .iter()
            .map(|f| {
                (
                    f.path.clone(),
                    f.line,
                    f.rule_id.clone(),
                    f.severity.clone(),
                )
            })
            .collect();
        let want: BTreeSet<(String, usize, String, String)> = shop
            .problems
            .iter()
            .filter(|p| p.source == ProblemSource::Model)
            .filter_map(|p| {
                p.at(at).map(|x| {
                    (
                        x.path.to_string(),
                        x.line,
                        p.rule.to_string(),
                        p.severity.as_str().to_string(),
                    )
                })
            })
            .collect();
        assert!(!want.is_empty());
        assert_eq!(got, want, "{at:?}");
        assert_eq!(findings.len(), want.len(), "{at:?}: one row per place");
    }
}

/// Every original critical or high problem the model found gets a scripted direct answer whose
/// quote is in the file at the newer commit; no other problem gets one.
#[test]
fn the_direct_answers_cover_each_original_critical_or_high_problem() {
    use FixtureCommit::{Fixed, Inspected, Later};
    let shop = build_acme_shop();
    assert!(shop.direct_answers(Inspected).is_empty());
    let mut verdicts = HashSet::new();
    for (from, to) in [(Inspected, Fixed), (Fixed, Later)] {
        let answered: Vec<CaseKind> = shop
            .direct_answers(to)
            .iter()
            .map(|(p, _)| p.case)
            .collect();
        for p in &shop.problems {
            let should = p.source == ProblemSource::Model
                && p.severity.is_critical_or_high()
                && p.at(from).is_some()
                // A removed file leaves no place to ask about.
                && p.case != CaseKind::FileDeleted;
            assert_eq!(
                answered.contains(&p.case),
                should,
                "{:?} from {from:?} to {to:?}",
                p.case
            );
        }
        for (p, answer) in shop.direct_answers(to) {
            verdicts.insert(answer.verdict);
            assert!(!answer.says.is_empty());
            let file = p
                .at(to)
                .or(p.at(from))
                .map(|x| x.path)
                .expect("an answered problem has a place");
            let text = show(&shop, to, file);
            assert!(
                text.lines().any(|l| l.trim() == answer.quote),
                "{:?}: the quote is not in {file} at {to:?}",
                p.case
            );
        }
    }
    assert_eq!(verdicts.len(), 3, "every verdict is scripted at least once");
}

#[test]
fn the_fixture_holds_no_secret_shaped_value_and_only_made_up_packages() {
    let shop = build_acme_shop();
    for at in FixtureCommit::ALL {
        for file in files_at(&shop, at) {
            let text = show(&shop, at, &file);
            let hits = camerata_secrets::detect_all(&text);
            assert!(hits.is_empty(), "{file} at {at:?}: {hits:?}");
        }
        let reply = shop.finder_reply(at).to_string();
        assert!(camerata_secrets::detect_all(&reply).is_empty(), "{at:?}");

        let manifest: serde_json::Value =
            serde_json::from_str(&show(&shop, at, "package.json")).expect("package.json parses");
        let deps = manifest["dependencies"].as_object().expect("dependencies");
        assert!(!deps.is_empty());
        for name in deps.keys() {
            assert!(
                name.starts_with("@acme-fixture/"),
                "{name} is not a made-up package"
            );
        }
    }
}

#[test]
fn checkout_moves_the_working_tree_between_commits() {
    let shop = build_acme_shop();
    let head = || git(shop.repo(), None, &["rev-parse", "HEAD"]);
    assert_eq!(head(), shop.commits.later);
    shop.checkout(FixtureCommit::Fixed);
    assert_eq!(head(), shop.commits.fixed);
    assert!(shop.repo().join("src/lib/logging.ts").is_file());
    assert!(!shop.repo().join("src/legacy/coupons.ts").exists());
    shop.checkout(FixtureCommit::Inspected);
    assert!(shop.repo().join("src/legacy/coupons.ts").is_file());
}
