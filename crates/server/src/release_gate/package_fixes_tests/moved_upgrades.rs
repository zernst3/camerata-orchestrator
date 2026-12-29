//! A problem a reviewer moves to the name of an upgrade: the upgrade keeps the name of the package
//! it was made for, the problem stays in its repository and a text on a group is not lost.

use std::collections::BTreeSet;

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};
use camerata_api_types::package_paths::TICKETS_CSV;

use super::after_review::{advisory, moved_to};
use super::*;
use crate::onboard::SealedReport;
use crate::report_export::overlay::splits::{is_named_by_a_split, split_subgroup_id};
use crate::report_export::{apply_overlay, summary_fingerprint, ReviewedReport};

const TO_4_17: &str = "Upgrade lodash from 4.17.0 to >= 4.17.21";
const TO_15: &str = "Upgrade lodash from 4.17.0 to >= 15.0.0";

/// The advisory `id` of `package` in `repo`, fixed in `fixed`.
fn of(repo: &str, package: &str, id: &str, fixed: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        snippet: package.to_string(),
        ..advisory(id, fixed)
    }
}

fn inspected(rows: Vec<Finding>) -> SealedReport {
    let repos: BTreeSet<String> = rows.iter().map(|f| f.repo.clone()).collect();
    let mut report = report_of(rows);
    report.repos = repos.into_iter().collect();
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    report.seal()
}

fn found<'a>(sealed: &'a SealedReport, repo: &str, id: &str) -> &'a Finding {
    let mut rows = sealed.findings.iter();
    rows.find(|f| f.repo == repo && f.detail.contains(id))
        .expect("the row")
}

/// The report after `edits` with the advisory `f` ruled out: by the store of decisions, and by an
/// older client's export request.
fn without(sealed: &SealedReport, f: &Finding, edits: &[Edit]) -> [ReviewedReport; 2] {
    let why = "the function is not used";
    let ruling = Decision {
        id: "decision-1".to_string(),
        key: f.site_key.clone(),
        state: DecisionState::FalsePositive,
        reason: why.to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "a reviewer".to_string(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        ruling_scope: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    };
    let older = HashMap::from([(finding_key(f), wire("FalsePositive", why))]);
    [
        apply_overlay(sealed, &[ruling], edits, &[]),
        apply_overlay(sealed, &[], edits, &[]).with_legacy_dispositions(older),
    ]
}

/// Repository, name and instruction of each upgrade on the Fix plan, sorted.
fn upgrades(entries: &Entries, json: &AuditReportJson) -> Vec<[String; 3]> {
    let plan = sheet(entries, v::FIX_PLAN);
    let [ids, names, texts] = [v::H_FIX_ID, v::H_FIX, v::H_WHAT_TO_DO].map(|h| column(&plan, h));
    let repo_of = |id: &String| {
        let mut patterns = json.sub_group_patterns.iter();
        patterns
            .find(|p| p.group == *id)
            .expect("the fix")
            .repo
            .clone()
    };
    let rows = ids.iter().zip(names).zip(texts);
    let mut out: Vec<_> = rows
        .map(|((id, name), text)| [repo_of(id), name, text])
        .collect();
    out.sort();
    out
}

#[test]
fn an_upgrade_keeps_the_name_of_its_package_with_another_one_moved_into_it() {
    // The moved problem before and after the others in the order of the rows.
    for (severity, named) in [
        ("critical", TO_15),
        ("low", TO_15),
        ("critical", TO_4_17),
        ("low", TO_4_17),
    ] {
        let mut qs = of("acme/shop", "qs@6.0.1", "SYN-ADV-3", "6.2.0");
        qs.severity = severity.to_string();
        let sealed = inspected(vec![
            qs,
            of("acme/shop", "lodash@4.17.0", "SYN-ADV-1", "4.17.21"),
            of("acme/shop", "lodash@4.17.0", "SYN-ADV-2", "15.0.0"),
        ]);
        let edits = [moved_to(named, found(&sealed, "acme/shop", "SYN-ADV-3"))];
        for reviewed in without(&sealed, found(&sealed, "acme/shop", "SYN-ADV-2"), &edits) {
            let (entries, json) = written_of(&reviewed, None);
            let [[_, name, what_to_do]] = &upgrades(&entries, &json)[..] else {
                panic!("{severity} {named}: {:?}", upgrades(&entries, &json));
            };
            assert_eq!(name, TO_4_17, "{severity} {named}");
            assert_eq!(
                what_to_do,
                "Upgrade lodash@4.17.0 to >= 4.17.21. This upgrade closes 2 advisories.",
                "{severity} {named}"
            );
            // The gate compares the name with the instruction.
            assert!(json.sub_group_patterns.iter().all(|p| !p.named_by_a_person));
            agrees(&entries, &json);
        }
    }
}

/// Two packages moved into an upgrade whose own advisories are ruled out: it is named by what is
/// left to do, never by the advisory nobody has to act on.
#[test]
fn an_upgrade_with_nothing_of_its_own_left_is_named_by_what_is_left() {
    let sealed = inspected(vec![
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-1", "15.0.0"),
        of("acme/shop", "qs@6.0.1", "SYN-ADV-2", "6.2.0"),
        of("acme/shop", "ws@7.0.0", "SYN-ADV-3", "7.4.1"),
    ]);
    let at = |id| found(&sealed, "acme/shop", id);
    let edits = [
        moved_to(TO_15, at("SYN-ADV-2")),
        moved_to(TO_15, at("SYN-ADV-3")),
    ];
    for reviewed in without(&sealed, at("SYN-ADV-1"), &edits) {
        let (entries, json) = written_of(&reviewed, None);
        let [[_, name, what_to_do]] = &upgrades(&entries, &json)[..] else {
            panic!("{:?}", upgrades(&entries, &json));
        };
        assert_eq!(name, "Upgrade qs from 6.0.1 to >= 6.2.0");
        assert!(
            what_to_do.starts_with("Upgrade qs@6.0.1 to >= 6.2.0."),
            "{what_to_do}"
        );
        agrees(&entries, &json);
    }
}

/// The problem moved there has an upgrade of its own: it joins that again, so the client reads one
/// upgrade of qs and not two of one name. A text on the group it was moved to keeps it there.
#[test]
fn a_moved_problem_goes_back_when_nothing_else_is_left_of_the_upgrade() {
    let sealed = inspected(vec![
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-1", "15.0.0"),
        of("acme/shop", "qs@6.0.1", "SYN-ADV-2", "6.2.0"),
        of("acme/shop", "qs@6.0.1", "SYN-ADV-3", "6.2.0"),
    ]);
    let at = |id| found(&sealed, "acme/shop", id);
    let text = Edit {
        id: "edit-text".to_string(),
        key: at("SYN-ADV-1").group_path[2].clone(),
        field: EditField::WhyBusiness,
        fingerprint_at_edit: summary_fingerprint(""),
        ..moved_to("The search page stops.", at("SYN-ADV-1"))
    };
    let edits = [moved_to(TO_15, at("SYN-ADV-3")), text];
    for (edits, upgrades_of_qs) in [(&edits[..1], 1), (&edits[..], 2)] {
        for reviewed in without(&sealed, at("SYN-ADV-1"), edits) {
            let (entries, json) = written_of(&reviewed, None);
            let said = upgrades(&entries, &json);
            assert_eq!(said.len(), upgrades_of_qs, "{said:?}");
            assert!(said
                .iter()
                .all(|u| u[1] == "Upgrade qs from 6.0.1 to >= 6.2.0"));
            agrees(&entries, &json);
        }
    }
}

fn two_repositories() -> SealedReport {
    inspected(vec![
        of("acme/portal", "lodash@4.17.0", "SYN-ADV-1", "4.17.21"),
        of("acme/portal", "lodash@4.17.0", "SYN-ADV-2", "15.0.0"),
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-1", "4.17.21"),
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-2", "15.0.0"),
        of("acme/shop", "qs@6.0.1", "SYN-ADV-3", "6.2.0"),
    ])
}

/// No upgrade the engine made holds a problem of another repository.
fn each_upgrade_has_one_repository(reviewed: &ReviewedReport) {
    let report = reviewed.report();
    for node in &report.tree.as_ref().expect("a tree").nodes {
        if node.id.starts_with("sub:") && !is_named_by_a_split(&node.id) {
            let rows = report.findings.iter();
            let inside = rows.filter(|f| node.members.contains(&f.site_key));
            let repos: BTreeSet<&str> = inside.map(|f| f.repo.as_str()).collect();
            assert!(repos.len() < 2, "{}: {repos:?}", node.label);
        }
    }
}

const PORTAL_AFTER: [&str; 3] = [
    "acme/portal",
    TO_4_17,
    "Upgrade lodash@4.17.0 to >= 4.17.21. This upgrade closes 1 advisory.",
];

#[test]
fn a_problem_stays_in_its_repository_when_two_have_an_upgrade_of_one_name() {
    let sealed = two_repositories();
    let edits = [moved_to(TO_15, found(&sealed, "acme/shop", "SYN-ADV-3"))];
    for reviewed in without(&sealed, found(&sealed, "acme/portal", "SYN-ADV-2"), &edits) {
        each_upgrade_has_one_repository(&reviewed);
        let (entries, json) = written_of(&reviewed, None);
        let said = upgrades(&entries, &json);
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0], PORTAL_AFTER);
        assert_eq!(said[1][..2], ["acme/shop", TO_15]);
        let starts = "Upgrade lodash@4.17.0 to >= 15.0.0. This upgrade closes 3 advisories.";
        assert!(said[1][2].starts_with(starts), "{said:?}");
        agrees(&entries, &json);
    }
}

/// The name exists in the other repository only, so the problem gets a group of its own there.
#[test]
fn an_upgrade_of_another_repository_is_no_match() {
    let sealed = two_repositories();
    let edits = [moved_to(TO_4_17, found(&sealed, "acme/shop", "SYN-ADV-3"))];
    for reviewed in without(&sealed, found(&sealed, "acme/portal", "SYN-ADV-2"), &edits) {
        each_upgrade_has_one_repository(&reviewed);
        let (entries, json) = written_of(&reviewed, None);
        let said = upgrades(&entries, &json);
        assert_eq!(said.len(), 3, "{said:?}");
        assert_eq!(said[0], PORTAL_AFTER);
        assert_eq!(said[1][..2], ["acme/shop", TO_15]);
        assert!(said[1][2].contains("closes 2 advisories"), "{said:?}");
        assert_eq!(said[2][..2], ["acme/shop", TO_4_17]);
        assert!(
            said[2][2].starts_with("Upgrade qs@6.0.1 to >= 6.2.0."),
            "{said:?}"
        );
        agrees(&entries, &json);
    }
}

/// Problems of two repositories moved to one name: after the ruling each joins the upgrade of its
/// own repository, and the one whose repository has none of the name stays.
#[test]
fn one_group_of_two_repositories_joins_each_upgrade_with_its_own_problems() {
    let mut rows = two_repositories().findings.clone();
    rows.push(of("acme/portal", "qs@6.0.1", "SYN-ADV-3", "6.2.0"));
    let sealed = inspected(rows);
    let edits = ["acme/portal", "acme/shop"]
        .map(|repo| moved_to(TO_4_17, found(&sealed, repo, "SYN-ADV-3")));
    for reviewed in without(&sealed, found(&sealed, "acme/portal", "SYN-ADV-2"), &edits) {
        each_upgrade_has_one_repository(&reviewed);
        let (entries, json) = written_of(&reviewed, None);
        let said = upgrades(&entries, &json);
        assert_eq!(said.len(), 3, "{said:?}");
        assert_eq!(said[0][..2], ["acme/portal", TO_4_17]);
        assert!(said[0][2].contains("closes 2 advisories"), "{said:?}");
        assert!(said[2][2].starts_with("Upgrade qs@6.0.1"), "{said:?}");
        agrees(&entries, &json);
    }
}

#[test]
fn a_text_on_a_group_is_not_lost_when_an_upgrade_gets_its_name() {
    let sealed = inspected(vec![
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-1", "4.17.21"),
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-2", "15.0.0"),
        of("acme/shop", "lodash@4.17.0", "SYN-ADV-3", "4.17.21"),
    ]);
    let moved = found(&sealed, "acme/shop", "SYN-ADV-3");
    let words = "The search page stops when somebody uses this.";
    for (field, new, groups) in [
        (EditField::WhyBusiness, words, 2),
        (EditField::WhyTechnical, words, 2),
        (EditField::Summary, words, 2),
        // A text that was taken back keeps nothing.
        (EditField::WhyBusiness, "", 1),
    ] {
        let text = Edit {
            id: "edit-text".to_string(),
            key: split_subgroup_id(&moved.group_path[1], TO_4_17),
            field,
            new: new.to_string(),
            fingerprint_at_edit: summary_fingerprint(""),
            ..moved_to(TO_4_17, moved)
        };
        let edits = [moved_to(TO_4_17, moved), text];
        for reviewed in without(&sealed, found(&sealed, "acme/shop", "SYN-ADV-2"), &edits) {
            let (entries, json) = written_of(&reviewed, None);
            assert_eq!(upgrades(&entries, &json).len(), groups, "{field:?} {new:?}");
            if field == EditField::WhyBusiness && !new.is_empty() {
                assert!(render_data_json(&json).unwrap().contains(words));
                let tickets = String::from_utf8_lossy(&entries[TICKETS_CSV]).to_string();
                assert!(tickets.contains(words), "{tickets}");
            }
            agrees(&entries, &json);
        }
    }
}
