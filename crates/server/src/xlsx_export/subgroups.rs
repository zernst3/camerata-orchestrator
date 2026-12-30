//! The Fix as the unit of the plan (design D16, item #1): what the Fix plan sheet, the ticket CSV
//! and the PDF's patterns each print about one change.
//!
//! A sub-group is one rule's places with one cause ([`SubgroupFacts`]). A Fix ([`FixFacts`]) is
//! the sub-groups whose places are one change (`review_tree::merge_fixes`), folded: every rule it
//! satisfies is listed with its citation, the effort is the largest band once, the severity the
//! worst, the fix order the earliest order among its places that are for
//! action (one rule, [`class_of_fix`]). Nothing is dropped: a rule
//! that covers only some of the Fix's places says which.
//!
//! Everything here is worked out ONCE from the same rows the other sheets are written from
//! ([`super::partition_rows_for`]) and the tree of the reviewed report, so a plan row, a ticket and
//! a pattern in the PDF agree by construction: the same sites, the same severity, the same fix.
//!
//! - Sites the reviewer marked a false positive, and sites ignored as accepted risk, are not in a
//!   plan row or a ticket. A sub-group with nothing left to fix has none.
//! - The fix is written once: the corpus remediation resolved with the sub-group's primary row's
//!   captures. The worked example is the primary's own `fix_specific`.
//! - The text that came from the group reviewer (label, cause, summary) has passed the prose checks
//!   ([`crate::report_export::prose_checks`]); a reviewer's reason for a split never appears, only
//!   the label they gave the sub-group.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::{severity_rank, title_case, vocabulary, DepRow, FindingRow};
use crate::onboard::SitePlace;
use crate::report_export::prose_checks::client_text;
use crate::report_export::{Disposition, ReviewedReport};
use crate::review_tree::{
    class_of_fix, class_of_place, is_thrown_out_id, place_list, FixClass, Listed, NodeLevel,
    RowPlaces,
};
use camerata_api_types::app_server::ComparedWith;

/// What the plan, the tickets and the PDF's patterns say for a report that has findings and no
/// review tree (one stored before the tree existed): there are no sub-groups to plan, and
/// printing nothing would read as "nothing to fix".
pub(crate) const NO_TREE_NOTE: &str =
    "This report has no review tree, so there are no fixes to plan. Every problem is on the \
     All problems sheet.";

/// [`NO_TREE_NOTE`] when `reviewed` has findings and no tree, empty otherwise.
pub(crate) fn no_tree_note(reviewed: &ReviewedReport) -> &'static str {
    let report = reviewed.report();
    if report.tree.is_none() && !report.findings.is_empty() {
        NO_TREE_NOTE
    } else {
        ""
    }
}

/// One site of a sub-group, as a ticket and a plan row name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SiteFact {
    pub site_id: String,
    pub repo: String,
    pub path: String,
    pub line: usize,
    /// The package of an advisory site: part of the place key.
    pub place_subject: String,
    /// The advisory of an advisory site ([`crate::dep_upgrade_groups::advisory_id`]), else empty.
    pub advisory_id: String,
    pub severity: String,
    /// What the row is ordered by ([`crate::report_export::urgency`]).
    pub urgency: crate::report_export::urgency::Urgency,
    pub headline: String,
    /// Every place the row names, its own first (`FindingRow::places`).
    pub places: Vec<SitePlace>,
    /// The other place the row's own was compared with (#1776): shown, never counted.
    pub compared_with: Option<ComparedWith>,
    /// What to check before the row's severity is settled, while nobody has.
    pub check: Option<crate::report_export::checks::CheckInFiles>,
    /// The row's review level wire name.
    pub review_level: String,
    pub escalated: bool,
    /// What a reviewer decided about the row, in words; empty while it is open.
    pub decided: String,
    /// Whether the reviewer edited the row and decided nothing; `decided` is empty then.
    pub edited: bool,
    /// Why the row waits for a reviewer, empty when it does not.
    pub waiting: String,
    /// The rule that flagged the row. Part of the place key, so it is the row's own even when the
    /// row was fitted to a library rule.
    pub rule_id: String,
    /// The rule the row is named by and counts under in its Fix ([`FindingRow::counted_rule_id`]):
    /// the library rule a finder-named row was fitted to (#696), else [`Self::rule_id`]. The
    /// title, `rule_known` and `citation` are this rule's. A sub-group can hold rows of several
    /// rules, and a Fix lists every one.
    pub counted_rule_id: String,
    pub rule_title: String,
    /// Whether the corpus has the rule; one it lacks is named by id beside its plain name.
    pub rule_known: bool,
    pub citation: String,
    /// Other rules that flagged this place and were collapsed into the row: `(rule id, title,
    /// citation)`. A Fix lists them as rules of its own, so a collapse never hides a rule.
    pub also_rules: Vec<(String, String, String, bool)>,
    /// The class of the place by the one place rule: every row at the place, whatever the rule or
    /// the Fix, decides it.
    pub class: FixClass,
    /// The outside tool that found the row (`eslint`), empty for a row no outside tool found. The
    /// Task rule reads it ([`super::tasks`]).
    pub tool: String,
    /// What that tool said about its own automatic fix on this row: `Some(true)` when it offered
    /// one its auto-fix applies, `Some(false)` when it offered none, and `None` when the row was
    /// saved before the scan recorded the tool's word (the Task rule then keeps its table).
    pub tool_fixable: Option<bool>,
}

impl SiteFact {
    /// The place, as the key that tells places apart.
    ///
    /// THE place key ([`crate::review_tree::place_key`]): a whole-file place is a place of its own
    /// rule, so the whole-file problems of two rules in one file are two places.
    pub fn place(&self) -> (String, String, usize, String) {
        let (repo, path, line, rule) = crate::review_tree::place_key(
            &self.repo,
            &self.path,
            self.line,
            &self.rule_id,
            &self.place_subject,
        );
        (repo.to_string(), path.to_string(), line, rule.to_string())
    }
}

/// A place as a cell prints it: the file alone for a whole-file place.
pub(super) fn place_label((repo, path, line, _): &SitePlace, multi_repo: bool) -> String {
    let at = if *line > 0 {
        format!("{path}:{line}")
    } else {
        path.clone()
    };
    if multi_repo && !repo.is_empty() {
        format!("{repo}/{at}")
    } else {
        at
    }
}

/// One sub-group with something to fix: one rule's places that share one cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubgroupFacts {
    /// The tree node id of the sub-group.
    pub id: String,
    /// The Fix the sub-group is in.
    pub fix_id: String,
    pub label: String,
    /// Whether a person wrote the label ([`ReviewedReport::is_named_by_a_person`]).
    pub named_by_a_person: bool,
    pub cause: String,
    /// What the architect reads at the sub-group. Reviewer-only: no client file prints it.
    pub summary: String,
    /// Why the sub-group matters to the client's business, written for the client.
    pub why_business: String,
    /// Why the sub-group matters technically, written for the client.
    pub why_technical: String,
    pub rule_id: String,
    pub rule_title: String,
    /// The standard the rule cites, as the workbook prints it.
    pub citation: String,
    pub category: String,
    /// The worst severity among the places still to fix, in title case.
    pub severity: String,
    /// The places still to fix: not a false positive and not accepted risk. Sorted by place.
    pub to_do: Vec<SiteFact>,
    /// Every place of the sub-group that is not a false positive (to do and ignored).
    pub live: Vec<SiteFact>,
    /// The effort most of the places to do carry: `low`, `medium`, `high` or empty.
    pub effort: String,
    /// The fix, written once.
    pub fix: String,
    /// The primary row's own fix for its code, as the worked example.
    pub worked_example: String,
    /// `fix` and `worked_example` with their code-span backticks intact (the PDF sets the code
    /// runs from them; every plain-text artifact reads the plain forms above).
    pub fix_raw: String,
    pub worked_example_raw: String,
    /// The place the worked example was written for, as a fix text names it.
    pub example_place: String,
    /// The Fix order of the sub-group, by the one Fix rule ([`class_of_fix`]).
    pub class: FixClass,
    pub is_dependency: bool,
    /// The versions a dependency upgrade moves and the advisories it closes (#1609). `None` for
    /// any other sub-group and for advisory rows that name no package.
    pub upgrade: Option<crate::dep_upgrade_groups::Upgrade>,
}

pub(crate) fn effort_majority<'a>(efforts: impl Iterator<Item = &'a str>) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for e in efforts.filter(|e| !e.is_empty()) {
        *counts.entry(e).or_default() += 1;
    }
    // The most common effort; on a tie the larger effort, so a plan never promises less than the
    // evidence supports.
    let order = |e: &str| match e {
        "high" => 2,
        "medium" => 1,
        _ => 0,
    };
    counts
        .into_iter()
        .max_by_key(|(e, n)| (*n, order(e)))
        .map(|(e, _)| e.to_string())
        .unwrap_or_default()
}

/// `src/handlers` for `src/handlers/users.rs`: at most the first two directories.
fn folder_of(repo: &str, path: &str, multi_repo: bool) -> String {
    let dirs: Vec<&str> = path.split('/').collect();
    let dir = if dirs.len() <= 1 {
        "(top level)".to_string()
    } else {
        dirs[..dirs.len() - 1]
            .iter()
            .take(2)
            .copied()
            .collect::<Vec<_>>()
            .join("/")
    };
    if multi_repo && !repo.is_empty() {
        format!("{repo}/{dir}")
    } else {
        dir
    }
}

fn top_folders(places: &[SitePlace], multi_repo: bool) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (repo, path, ..) in places {
        *counts.entry(folder_of(repo, path, multi_repo)).or_default() += 1;
    }
    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked
        .into_iter()
        .take(3)
        .map(|(dir, n)| format!("{dir} ({n})"))
        .collect()
}

/// The class of a dependency advisory by the one rule, from its severity and the reviewer's
/// decision (#1691): one planned for later is Later (an advisory has no effort estimate).
fn dependency_class(dep: &DepRow) -> FixClass {
    let bucket = crate::report_export::matrix_bucket(
        dep.disposition_kind.unwrap_or(Disposition::Unresolved),
        &dep.severity.to_ascii_lowercase(),
        None,
    );
    class_of_place([bucket])
}

fn severity_title(rank: u8) -> &'static str {
    match rank {
        0 => "Critical",
        1 => "High",
        2 => "Medium",
        _ => "Low",
    }
}

/// The fix every dependency sub-group states once.
const DEPENDENCY_FIX: &str = "Upgrade each package to the patched version listed on the \
     Dependencies sheet. Where no patched version exists yet, the Dependencies sheet says what to \
     do instead.";

/// `rows` under the group each belongs to, in the order they came in.
fn by_group<'a, R>(
    rows: &'a [R],
    group: impl Fn(&'a R) -> &'a String,
) -> HashMap<&'a str, Vec<&'a R>> {
    let mut out: HashMap<&str, Vec<&R>> = HashMap::new();
    for r in rows {
        out.entry(group(r).as_str()).or_default().push(r);
    }
    out
}

/// The sub-groups of `reviewed` with something to fix, one per rule group.
fn subgroup_facts_with(
    reviewed: &ReviewedReport,
    rows: &[FindingRow],
    deps: &[DepRow],
    corpus: Option<&camerata_rules::RuleSet>,
    include_closed: bool,
    fixes: &crate::review_tree::FixIndex,
) -> Vec<SubgroupFacts> {
    let report = reviewed.report();
    let Some(tree) = report.tree.as_ref() else {
        return Vec::new();
    };
    let place_classes = super::sheets::place_classes(rows);
    // Which row is the sub-group's primary: the row the grouping put first.
    let primary_ids: std::collections::HashSet<String> = report
        .findings
        .iter()
        .filter(|f| f.group_role == crate::review_tree::GroupRole::Primary)
        .map(|f| crate::report_export::site_id(&f.site_key))
        .collect();

    // The rows of each group, in the order of the report. Read once: a large report holds nearly as
    // many groups as rows, so a walk of every row for each group costs the square of them (#683).
    let rows_of = by_group(rows, |r| &r.facts.group);
    let deps_of = by_group(deps, |d| &d.facts.group);

    let mut out = Vec::new();
    for node in tree
        .nodes
        .iter()
        .filter(|n| n.level == NodeLevel::Subgroup && !is_thrown_out_id(&n.id))
    {
        // A rule group with rows in several repositories is in one Fix for each (#612), and a group
        // of open questions in one for each question. The rows know their Fix, so the group is read
        // once for each Fix, over the rows of that Fix.
        let own_rows = rows_of.get(node.id.as_str()).map_or(&[][..], Vec::as_slice);
        let own_deps = deps_of.get(node.id.as_str()).map_or(&[][..], Vec::as_slice);
        let rows_of_fix = by_group(own_rows, |r| &r.facts.fix_id);
        let deps_of_fix = by_group(own_deps, |d| &d.facts.fix_id);
        let variants: Vec<String> = match fixes.fixes_of_subgroup(&node.id) {
            [] => vec![String::new()],
            list => list.iter().map(|(_, id)| id.clone()).collect(),
        };
        for fix_id in variants {
            let in_group: Vec<&FindingRow> = rows_of_fix
                .get(fix_id.as_str())
                .into_iter()
                .flatten()
                .map(|r| **r)
                .collect();
            let dep_in_group: Vec<&DepRow> = deps_of_fix
                .get(fix_id.as_str())
                .into_iter()
                .flatten()
                .map(|d| **d)
                .collect();
            let label = super::fix_lead::client_label(node);
            let named_by_a_person = reviewed.is_named_by_a_person(node);
            let cause = client_text("cause", node.cause.as_deref().unwrap_or_default());
            let summary = client_text("summary", node.summary.as_deref().unwrap_or_default());
            let why_business = client_text(
                "why_business",
                node.why_business.as_deref().unwrap_or_default(),
            );
            let why_technical = client_text(
                "why_technical",
                node.why_technical.as_deref().unwrap_or_default(),
            );
            if !dep_in_group.is_empty() {
                // An advisory the reviewer, the baseline or a waiver accepted is shown in the Fix (it is
                // still a row of the group) and is never a change to make: it drives no severity, no
                // order and no place count, as an accepted problem row drives none. A Fix of only such advisories
                // has nothing still to fix: `to_do` is empty, and its severity and order are read from
                // all of its advisories (the Fix plan leaves it out, so only the sheets that list
                // every Fix show them).
                let is_to_do = |d: &&DepRow| super::sheets::dep_is_to_do(d);
                let driving: Vec<&DepRow> = dep_in_group
                    .iter()
                    .copied()
                    .filter(|d| is_to_do(d))
                    .collect();
                let rank = (if driving.is_empty() {
                    &dep_in_group
                } else {
                    &driving
                })
                .iter()
                .map(|d| severity_rank(&d.severity))
                .min()
                .unwrap_or(3);
                let severity = severity_title(rank).to_string();
                let site_of_dep = |d: &&DepRow| SiteFact {
                    site_id: d.facts.site_id.clone(),
                    repo: d.repo.clone(),
                    path: d.path.clone(),
                    line: 0,
                    place_subject: crate::review_tree::place_subject_of(
                        crate::dep_audit::DEP_AUDIT_RULE_ID,
                        0,
                        &d.package,
                    )
                    .to_string(),
                    advisory_id: d.advisory_id.clone(),
                    severity: title_case(&d.severity),
                    urgency: crate::report_export::urgency::Urgency::of_severity(&d.severity),
                    headline: format!("{}: {}", d.package, d.advisory),
                    places: d.places.at.clone(),
                    compared_with: None,
                    check: None,
                    review_level: d.facts.review_level.clone(),
                    escalated: d.facts.escalated,
                    edited: vocabulary::is_edited_not_decided(&d.disposition_label),
                    // Empty while nobody decided it, as on any other site.
                    decided: if vocabulary::is_undecided(&d.disposition_label) {
                        String::new()
                    } else {
                        d.disposition_label.clone()
                    },
                    waiting: String::new(),
                    rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
                    counted_rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
                    rule_title: super::fix_lead::DEPENDENCY_TITLE.to_string(),
                    rule_known: true,
                    citation: String::new(),
                    also_rules: Vec::new(),
                    class: dependency_class(d),
                    tool: String::new(),
                    tool_fixable: None,
                };
                let by_place_and_headline = |a: &SiteFact, b: &SiteFact| {
                    (&a.repo, &a.path, &a.headline).cmp(&(&b.repo, &b.path, &b.headline))
                };
                let mut sites: Vec<SiteFact> = dep_in_group.iter().map(site_of_dep).collect();
                sites.sort_by(by_place_and_headline);
                let mut to_do_sites: Vec<SiteFact> = driving.iter().map(site_of_dep).collect();
                to_do_sites.sort_by(by_place_and_headline);
                // A package that comes in through a parent is fixed by upgrading the parent
                // (#643), and a package no direct dependency reaches by an override (#828): the
                // Fix and its worked example say so, from the one producer the row's own Fix and
                // the Dependencies sheet read. Any other Fix keeps the package upgrade.
                //
                // The rows the upgrade is named by say it. What a person moved beside them counts
                // in what it closes, and gives the example only when those name no version.
                let (own, beside): (Vec<&DepRow>, Vec<&DepRow>) = dep_in_group
                    .iter()
                    .partition(|d| !reviewed.stands_beside_its_upgrade(&d.facts.site_id));
                let ups: Vec<&crate::dep_upgrade_groups::ParentUpgrade> = own
                    .iter()
                    .filter_map(|d| d.parent_upgrade.as_ref())
                    .collect();
                let overrides: Vec<&crate::dep_upgrade_groups::OverrideUpgrade> = own
                    .iter()
                    .filter_map(|d| d.override_upgrade.as_ref())
                    .collect();
                let all_via = ups.len() == own.len();
                let all_override = overrides.len() == own.len();
                let dependency_fix = all_via
                    .then(|| crate::dep_upgrade_groups::parent_upgrade_fix(&ups))
                    .flatten()
                    .or_else(|| {
                        all_override
                            .then(|| crate::dep_upgrade_groups::override_fix(&overrides))
                            .flatten()
                    })
                    .unwrap_or_else(|| DEPENDENCY_FIX.to_string());
                // How many advisories the upgrade closes, and whether to read the release notes first
                // (#1609): the sentences the review screen shows, from the same producer.
                let upgrade = crate::dep_upgrade_groups::Upgrade::of(
                    own.iter().filter_map(|d| d.upgrade_row.as_ref()),
                    beside.iter().filter_map(|d| d.upgrade_row.as_ref()),
                );
                // A Fix whose every row is an override row has one sentence, the highest fixed
                // version: its worked example states that one, not whichever row sorts first
                // (#828). Any other Fix shows its first row's own action.
                let override_example = all_override
                    .then(|| crate::dep_upgrade_groups::override_fix(&overrides))
                    .flatten();
                let to_reach = |package: &str| {
                    let moved = upgrade.as_ref().and_then(|u| u.move_of(package));
                    moved.and_then(|m| m.to.as_deref())
                };
                let example = override_example
                    .or_else(|| {
                        own.iter().chain(&beside).find_map(|d| {
                            match (&d.parent_upgrade, &d.override_upgrade) {
                                (Some(up), _) => {
                                    crate::dep_upgrade_groups::parent_upgrade_fix(&[up])
                                }
                                (None, Some(o)) => to_reach(&o.package)
                                    .map(|v| {
                                        crate::dep_upgrade_groups::override_label(&o.package, v)
                                    })
                                    .map(|label| format!("{label}."))
                                    .or_else(|| crate::dep_upgrade_groups::override_fix(&[o])),
                                // The version of the Fix's name, which fixes every advisory of
                                // the package, and never one row's own.
                                (None, None) => {
                                    let (package, _) =
                                        d.package.rsplit_once('@').unwrap_or((&d.package, ""));
                                    to_reach(package)
                                        .or(d.fixed_version.as_deref())
                                        .map(|v| format!("Upgrade {} to >= {v}.", d.package))
                                }
                            }
                        })
                    })
                    .unwrap_or_default();
                // What the upgrade closes stands beside the upgrade itself, and beside the general
                // advice only when no version is known.
                let noted = |text: String| match &upgrade {
                    Some(u) => format!("{text} {}", u.note()),
                    None => text,
                };
                let general = dependency_fix == DEPENDENCY_FIX;
                let (dependency_fix, example) = if general && !example.is_empty() {
                    (dependency_fix, noted(example))
                } else {
                    (noted(dependency_fix), example)
                };
                out.push(SubgroupFacts {
                    id: node.id.clone(),
                    fix_id,
                    label,
                    named_by_a_person,
                    cause: cause.text,
                    summary: summary.text,
                    why_business: why_business.text,
                    why_technical: why_technical.text,
                    rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
                    rule_title: super::fix_lead::DEPENDENCY_TITLE.to_string(),
                    citation: String::new(),
                    category: crate::report_export::category_for(
                        crate::dep_audit::DEP_AUDIT_RULE_ID,
                        None,
                    ),
                    class: class_of_fix(
                        (if to_do_sites.is_empty() {
                            &sites
                        } else {
                            &to_do_sites
                        })
                        .iter()
                        .map(|s| s.class),
                    ),
                    severity,
                    live: sites,
                    to_do: to_do_sites,
                    effort: String::new(),
                    fix_raw: dependency_fix.clone(),
                    fix: dependency_fix,
                    worked_example_raw: example.clone(),
                    worked_example: example,
                    example_place: String::new(),
                    is_dependency: true,
                    upgrade,
                });
                continue;
            }

            let live: Vec<&FindingRow> = in_group.iter().copied().filter(|r| !r.is_fp).collect();
            let to_do: Vec<&FindingRow> = live
                .iter()
                .copied()
                .filter(|r| {
                    // Only a problem row (a defect or a departure) is a change still to make; a
                    // convention row or a row for a rule that could not be completed is not, so the
                    // Fix plan and the count of Fixes to do (and the gate's recount) agree. Whether
                    // the change is still to make is THE predicate ([`super::sheets::row_is_to_do`]).
                    crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&r.kind.tag())
                        && super::sheets::row_is_to_do(r)
                })
                .collect();
            if to_do.is_empty() && (!include_closed || live.is_empty()) {
                continue;
            }
            // A sub-group with nothing left to fix describes itself from its ignored sites.
            let basis: &[&FindingRow] = if to_do.is_empty() { &live } else { &to_do };
            let primary = basis
                .iter()
                .copied()
                .find(|r| primary_ids.contains(&r.facts.site_id))
                .unwrap_or(basis[0]);
            let rank = basis
                .iter()
                .map(|r| severity_rank(&r.severity))
                .min()
                .unwrap_or(3);
            let severity = severity_title(rank).to_string();
            let effort = effort_majority(basis.iter().map(|r| r.effort.as_str()));
            let site_of = |r: &&FindingRow| SiteFact {
                site_id: r.facts.site_id.clone(),
                repo: r.repo.clone(),
                path: r.path.clone(),
                line: r.line,
                place_subject: r.place_subject.clone(),
                advisory_id: String::new(),
                severity: title_case(&r.severity),
                urgency: r.urgency,
                headline: r.headline.clone(),
                places: r.places.at.clone(),
                compared_with: r.compared_with.clone(),
                check: r.check().cloned(),
                review_level: r.facts.review_level.clone(),
                escalated: r.facts.escalated,
                decided: super::sheets::decision_so_far(r),
                edited: super::sheets::is_edited(r),
                waiting: r.why_waiting.clone().unwrap_or_default(),
                rule_id: r.rule_id.clone(),
                counted_rule_id: r.counted_rule_id().to_string(),
                rule_title: own_name(r.counted_rule_id(), corpus).0,
                rule_known: own_name(r.counted_rule_id(), corpus).1,
                citation: counted_citation(r, corpus),
                also_rules: also_rules_of(r, corpus),
                class: {
                    let (repo, path, line, rule) = crate::review_tree::place_key(
                        &r.repo,
                        &r.path,
                        r.line,
                        &r.rule_id,
                        &r.place_subject,
                    );
                    place_classes
                        .get(&(repo.to_string(), path.to_string(), line, rule.to_string()))
                        .copied()
                        // Fail closed: a row whose place is unknown is not settled.
                        .unwrap_or(FixClass::NeedsDecision)
                },
                tool: r
                    .provenance
                    .strip_prefix("Preview: ")
                    .unwrap_or_default()
                    .to_string(),
                tool_fixable: r.tool_fixable,
            };
            let by_place = |a: &SiteFact, b: &SiteFact| {
                (&a.repo, &a.path, a.line, &a.site_id).cmp(&(&b.repo, &b.path, b.line, &b.site_id))
            };
            let mut sites: Vec<SiteFact> = to_do.iter().map(site_of).collect();
            sites.sort_by(by_place);
            // A question has no group: what the review wrote of all questions together is not its
            // text. It is called by its own headline, and says nothing of a cause or of a reason
            // that is not its own.
            let asked = crate::review_tree::questions::is_question(&primary.rule_id);
            let own = |text: String| if asked { String::new() } else { text };
            let mut live_sites: Vec<SiteFact> = live.iter().map(site_of).collect();
            live_sites.sort_by(by_place);
            out.push(SubgroupFacts {
                id: node.id.clone(),
                fix_id,
                label: if asked {
                    client_text("label", &primary.headline).text
                } else {
                    label
                },
                named_by_a_person,
                cause: own(cause.text),
                summary: own(summary.text),
                why_business: own(why_business.text),
                why_technical: own(why_technical.text),
                rule_id: primary.counted_rule_id().to_string(),
                rule_title: own_name(primary.counted_rule_id(), corpus).0,
                citation: counted_citation(primary, corpus),
                category: primary.category.clone(),
                class: class_of_fix(
                    if sites.is_empty() {
                        &live_sites
                    } else {
                        &sites
                    }
                    .iter()
                    .map(|s| s.class),
                ),
                severity,
                to_do: sites,
                live: live_sites,
                effort,
                fix: if asked && primary.fix.is_none() && primary.fix_specific.is_none() {
                    vocabulary::NO_FIX_WRITTEN.to_string()
                } else {
                    primary.fix.clone().unwrap_or_default()
                },
                worked_example: primary.fix_specific.clone().unwrap_or_default(),
                fix_raw: if asked && primary.fix.is_none() && primary.fix_specific.is_none() {
                    vocabulary::NO_FIX_WRITTEN.to_string()
                } else {
                    primary.fix_raw.clone().unwrap_or_default()
                },
                worked_example_raw: primary.fix_specific_raw.clone().unwrap_or_default(),
                example_place: crate::report_export::heading_fix::place_name(
                    &primary.repo,
                    &primary.path,
                    primary.line,
                    primary.multi_repo,
                ),
                is_dependency: false,
                upgrade: None,
            });
        }
    }
    out
}

/// A rule's own name and whether the corpus knows it. A rule the corpus lacks (a rule the model
/// invented) is named by its id written as a plain name, never by the title of the rule that
/// grounds its citation, so a Fix never says it closes a rule it does not.
pub(crate) fn own_name(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> (String, bool) {
    match corpus.and_then(|c| c.get_by_id(rule_id)) {
        Some(rule) => (rule.title.clone(), true),
        None => (crate::client_text::plain_rule_name(rule_id), false),
    }
}

/// The standard a row's counted rule cites, as the workbook prints it: the row's own citation,
/// or for a row fitted to a library rule (#696) that rule's.
fn counted_citation(row: &FindingRow, corpus: Option<&camerata_rules::RuleSet>) -> String {
    if row.fitted_from().is_some() {
        crate::report_export::resolve_citation(row.counted_rule_id(), None, corpus).label
    } else {
        row.citation_label.clone()
    }
}

/// The rules other than the row's own that flagged its place: the sources collapsed into it and
/// the sites absorbed into it, each once, with title and citation.
fn also_rules_of(
    row: &FindingRow,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<(String, String, String, bool)> {
    let mut ids: Vec<&str> = Vec::new();
    for id in row
        .flagged_by
        .iter()
        .map(|b| b.rule_id.as_str())
        .chain(row.also_locations.iter().map(|l| l.rule_id.as_str()))
        .chain(row.also_match_ids.iter().map(String::as_str))
    {
        // A made-up id that was fitted is its library rule's here, as its own rows are (#742):
        // never a rule of the Fix of its own beside the rule it counts under.
        let id = row.counted_id_of(id);
        if !id.is_empty() && id != row.rule_id && id != row.counted_rule_id() && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids.into_iter()
        .map(|id| {
            let (title, known) = own_name(id, corpus);
            (
                id.to_string(),
                title,
                crate::report_export::resolve_citation(id, None, corpus).label,
                known,
            )
        })
        .collect()
}

/// One rule a Fix satisfies, with where it applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixRule {
    pub rule_id: String,
    pub title: String,
    /// Whether the corpus has the rule. One it lacks is written with its id beside its name.
    pub known: bool,
    /// The standard the rule cites.
    pub citation: String,
    /// The worst severity of the rule's places in the Fix, in title case.
    pub severity: String,
    /// How many of the Fix's places the rule covers.
    pub places: usize,
    /// The rule's own places, named, when it covers only some of the Fix's places; empty when it
    /// covers them all.
    pub only_at: Vec<String>,
    /// Open while one place of the rule is undecided; otherwise how it was decided.
    pub state: RuleState,
    /// Whether the reviewer edited every place of the rule that nobody decided.
    pub edited: bool,
    /// Why the rule's open places wait for a reviewer, when they do.
    pub waiting: String,
}

impl FixRule {
    /// The rule as a line of the Rules column: its title, and where, when it is not everywhere.
    pub fn line(&self, fix_places: usize) -> String {
        let name = if self.known {
            self.title.clone()
        } else {
            format!("{} ({})", self.title, self.rule_id)
        };
        if self.only_at.is_empty() {
            name
        } else {
            vocabulary::rule_at_places(&name, &self.only_at, fix_places)
        }
    }
}

/// What a reviewer has decided about one rule's places in a Fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuleState {
    /// At least one place is undecided.
    Open,
    /// Every place was decided alike (the words), or the rule has nothing left to decide.
    Decided(String),
    /// Decided, and not alike.
    Mixed,
}

/// A Fix: the sub-groups that are one change, folded into one plan row, one ticket and one
/// pattern. The fields every consumer read from a sub-group before are here under the same names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixFacts {
    /// The Fix id (`review_tree::FixNode::id`).
    pub id: String,
    /// The ids of the rule groups folded into it, the primary's first.
    pub members: Vec<String>,
    /// The primary member's label, cause and summary.
    pub label: String,
    /// Whether a person wrote the label.
    pub named_by_a_person: bool,
    pub cause: String,
    /// The primary's summary. Reviewer-only: no client file prints it.
    pub summary: String,
    /// The primary's business reason, written for the client.
    pub why_business: String,
    /// The primary's technical reason, written for the client.
    pub why_technical: String,
    /// The primary rule.
    pub rule_id: String,
    pub rule_title: String,
    /// Every rule the Fix satisfies, worst severity first. Never empty.
    pub rules: Vec<FixRule>,
    /// The areas of the rules, once each, comma separated.
    pub category: String,
    /// The worst severity among the places still to fix, in title case.
    pub severity: String,
    /// The places still to fix, each once. Sorted by place.
    pub to_do: Vec<SiteFact>,
    /// Places the reviewer ignored as accepted risk.
    pub ignored: usize,
    /// The Fix's list "found" ([`place_list`]), sorted: what is still to fix and the accepted risks.
    pub found_places: Vec<SitePlace>,
    /// Its list "to do", sorted.
    pub to_do_places: Vec<SitePlace>,
    /// Live places by review level wire name.
    pub review_levels: BTreeMap<String, usize>,
    /// Live places the group reviewer escalated.
    pub escalated: usize,
    /// The largest effort among the members: `low`, `medium`, `high` or empty. Counted once.
    pub effort: String,
    /// What the plan is ordered by inside First, Next and Later.
    pub urgency: crate::report_export::urgency::Urgency,
    /// The fix, one entry for each distinct text, the primary's first.
    pub fix: String,
    /// The primary's own fix for its code, as the worked example.
    pub worked_example: String,
    /// The other places its places to do were compared with (#1776), each once: shown beside the
    /// Fix's own places and never counted as one.
    pub compared_with: Vec<ComparedWith>,
    /// The open checks its places to do depend on, each once with its places.
    pub checks: Vec<crate::report_export::checks::FixCheck>,
    /// `fix` and `worked_example` with their code-span backticks intact (see [`SubgroupFacts`]).
    pub fix_raw: String,
    pub worked_example_raw: String,
    /// The three folders holding most of the places to do, with their counts.
    pub folders: Vec<String>,
    /// The Fix order, or the class when no place of it is for action: [`class_of_fix`] over the
    /// places still to fix (every live place when none is).
    pub class: FixClass,
    pub is_dependency: bool,
    /// The versions a dependency upgrade moves and the advisories it closes (#1609).
    pub upgrade: Option<crate::dep_upgrade_groups::Upgrade>,
    /// Where the Fix stands with the reviewer, in words: Open with counts, the state all its
    /// rules share, or Mixed. Empty when there is nothing to decide.
    pub decision: String,
    /// The other fixes this one shares places with without containing them.
    pub shares: Vec<String>,
    /// The repository of a Fix split from a Fix that spanned several (#612); empty otherwise.
    pub repo: String,
    /// The other Fixes split from the same Fix: the same change in another repository.
    pub siblings: Vec<String>,
    /// What the Fix covers in plain words ([`vocabulary::fix_covers`]): the places still to fix,
    /// counted as the Places cell counts them, and, for an upgrade, the advisories still to fix.
    pub covers: String,
    /// The advisories of an upgrade still to fix (zero for any other Fix).
    pub covers_advisories: usize,
    /// Who found the rows still to fix, once each and sorted: the name of an outside tool, or the
    /// empty string for a row no outside tool found. Read from every row, before the rows at one
    /// place are folded, so a place a tool and a model both flagged names both.
    pub found_by: Vec<String>,
}

fn effort_rank(effort: &str) -> u8 {
    match effort {
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

pub(super) fn level_strength(level: &str) -> u8 {
    if level == "personally_reviewed" {
        3
    } else if level.starts_with("reviewed_as_pattern") {
        2
    } else if level == "engine_verified" {
        1
    } else {
        0
    }
}

/// `sites`, each place once: the worst severity's row stands for it, and the place is escalated when
/// any row at it is.
fn union_places<'a>(lists: impl Iterator<Item = &'a [SiteFact]>) -> Vec<SiteFact> {
    let mut by_place: BTreeMap<(String, String, usize, String), SiteFact> = BTreeMap::new();
    for site in lists.flatten() {
        match by_place.get_mut(&site.place()) {
            None => {
                by_place.insert(site.place(), site.clone());
            }
            Some(kept) => {
                let escalated = kept.escalated || site.escalated;
                let urgency = kept.urgency.min(site.urgency);
                let stronger =
                    level_strength(&site.review_level) > level_strength(&kept.review_level);
                let level = if stronger {
                    site.review_level.clone()
                } else {
                    kept.review_level.clone()
                };
                if severity_rank(&site.severity.to_ascii_lowercase())
                    < severity_rank(&kept.severity.to_ascii_lowercase())
                {
                    *kept = site.clone();
                }
                kept.escalated = escalated;
                kept.urgency = urgency;
                kept.review_level = level;
            }
        }
    }
    by_place.into_values().collect()
}

/// The severity rank of a Fix (0 critical to 3 low): the worst of the places still to fix, or,
/// when none is, the worst of every place of the Fix. THE one rule: the Fix plan, the tickets, the
/// PDF lines and the headline counts all read a Fix's severity through it, and the release gate
/// restates it from the rows' files (#626).
pub(crate) fn fix_severity_rank<'a>(
    to_do: impl Iterator<Item = &'a str>,
    live: impl Iterator<Item = &'a str>,
) -> u8 {
    let rank_of = |s: &str| severity_rank(&s.to_ascii_lowercase());
    to_do
        .map(rank_of)
        .min()
        .or_else(|| live.map(rank_of).min())
        .unwrap_or(3)
}

fn fold_fix(
    id: &str,
    mut members: Vec<SubgroupFacts>,
    lead: Option<&str>,
    node: Option<&crate::review_tree::FixNode>,
    rows: &[&RowPlaces],
    multi_repo: bool,
) -> FixFacts {
    // The two lists of the Fix: every number of places it prints is the length of one.
    let list = |which| {
        let mut places = place_list(rows.iter().copied(), which);
        places.sort();
        places
    };
    let (found_places, to_do_places) = (list(Listed::Found), list(Listed::ToDo));
    // The primary: the group the Fix is called by (`fix_lead`), then the worst severity, then the
    // earliest fix order, then the id.
    members.sort_by_key(|m| {
        (
            lead != Some(m.id.as_str()),
            severity_rank(&m.severity.to_ascii_lowercase()),
            m.class,
            m.id.clone(),
        )
    });
    let primary = &members[0];
    let is_dependency = primary.is_dependency;
    let live_all: Vec<SiteFact> = if is_dependency {
        members.iter().flat_map(|m| m.live.clone()).collect()
    } else {
        union_places(members.iter().map(|m| m.live.as_slice()))
    };
    let to_do_all: Vec<SiteFact> = if is_dependency {
        members.iter().flat_map(|m| m.to_do.clone()).collect()
    } else {
        union_places(members.iter().map(|m| m.to_do.as_slice()))
    };
    let mut review_levels: BTreeMap<String, usize> = BTreeMap::new();
    for s in &live_all {
        *review_levels.entry(s.review_level.clone()).or_default() += 1;
    }
    let severity = severity_title(fix_severity_rank(
        to_do_all.iter().map(|s| s.severity.as_str()),
        live_all.iter().map(|s| s.severity.as_str()),
    ))
    .to_string();
    // As urgent as its most urgent problem still to do, or that was found when nothing is.
    let urgency = if to_do_all.is_empty() {
        &live_all
    } else {
        &to_do_all
    }
    .iter()
    .map(|s| s.urgency)
    .min()
    .unwrap_or_default();
    // The size of the work that is left: a rule group with nothing to do adds none, so the Fix has
    // one estimate whether or not its closed groups were read ([`efforts_by_fix`] says the same).
    let some_to_do = members.iter().any(|m| !m.to_do.is_empty());
    let effort = members
        .iter()
        .filter(|m| !some_to_do || !m.to_do.is_empty())
        .map(|m| m.effort.as_str())
        .max_by_key(|e| effort_rank(e))
        .unwrap_or_default()
        .to_string();
    // The Fix's order is the one Fix rule over its own places, not the earliest of its members:
    // a place two members share counts once, as it does everywhere else.
    let class = class_of_fix(
        if to_do_all.is_empty() {
            &live_all
        } else {
            &to_do_all
        }
        .iter()
        .map(|s| s.class),
    );

    // Every rule, once, with the places it covers.
    struct Acc {
        title: String,
        known: bool,
        citation: String,
        rank: u8,
        order: usize,
        places: std::collections::BTreeSet<SitePlace>,
        open: bool,
        /// One of the undecided places was not edited by the reviewer either.
        untouched: bool,
        decided: Vec<String>,
        waiting: String,
    }
    let basis = |m: &SubgroupFacts| -> Vec<SiteFact> {
        if m.to_do.is_empty() {
            m.live.clone()
        } else {
            m.to_do.clone()
        }
    };
    let mut accs: BTreeMap<String, Acc> = BTreeMap::new();
    let mut extra: BTreeMap<String, Acc> = BTreeMap::new();
    fn blank(title: &str, known: bool, citation: &str, order: usize) -> Acc {
        Acc {
            title: title.to_string(),
            known,
            citation: citation.to_string(),
            rank: 9,
            order,
            places: Default::default(),
            open: false,
            untouched: false,
            decided: Vec::new(),
            waiting: String::new(),
        }
    }
    fn note(acc: &mut Acc, site: &SiteFact, in_to_do: bool) {
        acc.rank = acc
            .rank
            .min(severity_rank(&site.severity.to_ascii_lowercase()));
        acc.places.extend(site.places.iter().cloned());
        if !in_to_do {
            return;
        }
        if site.decided.is_empty() {
            acc.open = true;
            acc.untouched |= !site.edited;
            if acc.waiting.is_empty() {
                acc.waiting.clone_from(&site.waiting);
            }
        } else {
            acc.decided.push(site.decided.clone());
        }
    }
    for (order, m) in members.iter().enumerate() {
        let in_to_do = !m.to_do.is_empty();
        for site in basis(m) {
            // A row fitted to a library rule is that rule's in the Fix (#696): one rule, counted
            // once, never the finder's own name beside it.
            let acc = accs
                .entry(site.counted_rule_id.clone())
                .or_insert_with(|| blank(&site.rule_title, site.rule_known, &site.citation, order));
            note(acc, &site, in_to_do);
            // A rule collapsed into the row is a rule of the Fix at the row's place.
            for (rule_id, title, citation, known) in &site.also_rules {
                let other = extra
                    .entry(rule_id.clone())
                    .or_insert_with(|| blank(title, *known, citation, order + members.len()));
                note(other, &site, in_to_do);
            }
        }
    }
    // A rule that was also collapsed into another keeps the entry of its own sub-group.
    for (rule_id, acc) in extra {
        accs.entry(rule_id).or_insert(acc);
    }
    let fix_places = if to_do_all.is_empty() {
        found_places.len()
    } else {
        to_do_places.len()
    };
    let mut rules: Vec<(u8, usize, String, FixRule)> = accs
        .into_iter()
        .map(|(rule_id, acc)| {
            let only_at = if acc.places.len() < fix_places {
                acc.places
                    .iter()
                    .map(|at| place_label(at, multi_repo))
                    .collect()
            } else {
                Vec::new()
            };
            let state = if acc.open {
                RuleState::Open
            } else if acc.decided.is_empty() {
                RuleState::Decided(String::new())
            } else if acc.decided.iter().all(|d| *d == acc.decided[0]) {
                RuleState::Decided(acc.decided[0].clone())
            } else {
                RuleState::Mixed
            };
            (
                acc.rank,
                acc.order,
                rule_id.clone(),
                FixRule {
                    rule_id,
                    title: acc.title,
                    known: acc.known,
                    citation: acc.citation,
                    severity: severity_title(acc.rank).to_string(),
                    places: acc.places.len(),
                    only_at,
                    state,
                    edited: acc.open && !acc.untouched,
                    waiting: acc.waiting,
                },
            )
        })
        .collect();
    rules.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    let rules: Vec<FixRule> = rules.into_iter().map(|r| r.3).collect();
    let decision = decision_of(&rules, &to_do_all);

    // The first member heads the Fix, so its text leads. Texts of several rules each name theirs
    // (#1772).
    use crate::report_export::heading_fix as h;
    let fix = h::join_fixes(
        members
            .iter()
            .map(|m| (m.rule_title.as_str(), m.fix.as_str())),
    );
    let fix_raw = h::join_fixes(
        members
            .iter()
            .map(|m| (m.rule_title.as_str(), m.fix_raw.as_str())),
    );
    let (mut fix, mut fix_raw) = (fix, fix_raw);
    let (worked_example, worked_example_raw) = members
        .iter()
        .enumerate()
        .find(|(_, m)| !m.worked_example.is_empty())
        .map(|(i, m)| {
            // A fix written for one of several places says for which.
            let named = |t: &str| {
                let is_the_only_place = i == 0 && fix_places <= 1;
                if t.is_empty()
                    || is_the_only_place
                    || m.example_place.is_empty()
                    || h::is_written_for_another_place(t)
                {
                    t.to_string()
                } else {
                    h::written_for(&m.example_place, t)
                }
            };
            (named(&m.worked_example), named(&m.worked_example_raw))
        })
        .unwrap_or_default();
    // The plan and the ticket never stand there with no word on what to do.
    if fix.is_empty() && worked_example.is_empty() {
        fix = vocabulary::NO_FIX_WRITTEN.to_string();
        fix_raw.clone_from(&fix);
    }
    let mut categories: Vec<String> = Vec::new();
    for m in &members {
        if !m.category.is_empty() && !categories.contains(&m.category) {
            categories.push(m.category.clone());
        }
    }
    // An advisory in two lockfiles is two rows and one advisory: the number `Upgrade::note` states.
    let covers_advisories = if is_dependency {
        crate::dep_upgrade_groups::distinct_advisories(
            to_do_all.iter().map(|s| s.advisory_id.as_str()),
        )
    } else {
        0
    };
    FixFacts {
        id: id.to_string(),
        members: members.iter().map(|m| m.id.clone()).collect(),
        label: primary.label.clone(),
        named_by_a_person: primary.named_by_a_person,
        cause: primary.cause.clone(),
        summary: primary.summary.clone(),
        why_business: primary.why_business.clone(),
        why_technical: primary.why_technical.clone(),
        rule_id: primary.rule_id.clone(),
        rule_title: primary.rule_title.clone(),
        rules,
        category: categories.join(", "),
        severity,
        ignored: found_places.len() - to_do_places.len(),
        review_levels,
        escalated: live_all.iter().filter(|s| s.escalated).count(),
        effort,
        urgency,
        fix,
        fix_raw,
        worked_example,
        worked_example_raw,
        compared_with: members
            .iter()
            .flat_map(|m| m.to_do.iter())
            .filter_map(|s| s.compared_with.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        checks: crate::report_export::checks::gathered(
            members.iter().flat_map(|m| m.to_do.iter()).filter_map(|s| {
                let check = s.check.as_ref()?;
                Some((check, s.severity.as_str(), s.places.as_slice()))
            }),
        ),
        folders: top_folders(
            if to_do_places.is_empty() {
                &found_places
            } else {
                &to_do_places
            },
            multi_repo,
        ),
        class,
        is_dependency,
        upgrade: primary.upgrade.clone(),
        decision,
        shares: Vec::new(),
        repo: node.map(|n| n.repo.clone()).unwrap_or_default(),
        siblings: Vec::new(),
        covers: vocabulary::fix_covers(is_dependency, covers_advisories, to_do_places.len()),
        covers_advisories,
        found_by: members
            .iter()
            .flat_map(|m| m.to_do.iter().map(|s| s.tool.clone()))
            .collect::<std::collections::BTreeSet<String>>()
            .into_iter()
            .collect(),
        to_do: to_do_all,
        found_places,
        to_do_places,
    }
}

/// Where a Fix stands with the reviewer, from its rules' states and its sites still to fix. Empty
/// when nothing is left to fix.
fn decision_of(rules: &[FixRule], to_do: &[SiteFact]) -> String {
    if to_do.is_empty() || rules.is_empty() {
        return String::new();
    }
    let open = rules.iter().filter(|r| r.state == RuleState::Open).count();
    let decided: Vec<&RuleState> = rules
        .iter()
        .map(|r| &r.state)
        .filter(|s| **s != RuleState::Open)
        .collect();
    let alike = |states: &[&RuleState]| -> Option<String> {
        match states.first() {
            Some(RuleState::Decided(words))
                if states
                    .iter()
                    .all(|s| **s == RuleState::Decided(words.clone())) =>
            {
                Some(words.clone())
            }
            _ => None,
        }
    };
    let mut text = if open == 0 {
        match alike(&decided) {
            Some(words) if !words.is_empty() => words,
            Some(_) => String::new(),
            None => vocabulary::MIXED_SEE_RULES.to_string(),
        }
    } else if decided.is_empty() {
        // No rule is decided everywhere, but some of its places may be.
        let edited = to_do.iter().filter(|s| s.edited).count();
        let said: Vec<&String> = to_do
            .iter()
            .map(|s| &s.decided)
            .filter(|d| !d.is_empty())
            .collect();
        match said.first() {
            None => vocabulary::nothing_decided(edited, to_do.len(), ["problem", "problems"]),
            Some(first) => {
                let state = if said.iter().all(|d| d == first) {
                    first.as_str()
                } else {
                    vocabulary::DECIDED
                };
                let words = ["problem", "problems"];
                vocabulary::partly_decided(said.len(), edited, to_do.len(), words, state)
            }
        }
    } else {
        let state = alike(&decided).unwrap_or_else(|| vocabulary::DECIDED.to_string());
        let edited = rules.iter().filter(|r| r.edited).count();
        vocabulary::partly_decided(
            decided.len(),
            edited,
            rules.len(),
            ["rule", "rules"],
            &state,
        )
    };
    for r in rules
        .iter()
        .filter(|r| r.state == RuleState::Open && !r.waiting.is_empty())
    {
        text.push_str(&format!(
            "\n{}: {}: {}",
            vocabulary::WAITING,
            r.title,
            r.waiting
        ));
    }
    text
}

#[cfg(test)]
thread_local! {
    /// How many times this thread folded the Fixes ([`fix_facts`]), for the tests that pin how
    /// often a surface folds them.
    pub(crate) static FIX_FOLDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The size of each Fix (or of a rule group with no Fix), by its id, read from the rows alone: what
/// [`fold_fix`] gives the Fix, for the estimate a row prints beside its own place.
pub(super) fn efforts_by_fix(rows: &[FindingRow]) -> HashMap<String, String> {
    let mut groups: BTreeMap<(&str, &str), Vec<&FindingRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| !r.is_fp) {
        let fix = Some(r.facts.fix_id.as_str()).filter(|id| !id.is_empty());
        let group = r.facts.group.as_str();
        groups
            .entry((fix.unwrap_or(group), group))
            .or_default()
            .push(r);
    }
    let to_do = |r: &&&FindingRow| {
        super::ALL_PROBLEMS_SHEET_KINDS.contains(&r.kind.tag()) && super::sheets::row_is_to_do(r)
    };
    let mut open: HashMap<String, Vec<String>> = HashMap::new();
    let mut closed: HashMap<String, Vec<String>> = HashMap::new();
    for ((fix, _), members) in groups {
        let left: Vec<&str> = members
            .iter()
            .filter(to_do)
            .map(|r| r.effort.as_str())
            .collect();
        let (into, effort) = if left.is_empty() {
            let all = members.iter().map(|r| r.effort.as_str());
            (&mut closed, effort_majority(all))
        } else {
            (&mut open, effort_majority(left.into_iter()))
        };
        into.entry(fix.to_string()).or_default().push(effort);
    }
    for (fix, efforts) in closed {
        open.entry(fix).or_insert(efforts);
    }
    open.into_iter()
        .map(|(fix, efforts)| {
            let biggest = efforts.into_iter().max_by_key(|e| effort_rank(e));
            (fix, biggest.unwrap_or_default())
        })
        .collect()
}

/// The Fixes of `reviewed` with something to fix, folded from the report's rule groups (see
/// `review_tree::merge_fixes`); optionally keeping the Fixes with nothing left to fix (every place
/// ignored as accepted risk), which the PDF's patterns keep: an accepted risk is still a pattern the
/// report describes. The plan and the tickets do not. Unordered; [`in_plan_order`] orders.
pub(crate) fn fix_facts(
    reviewed: &ReviewedReport,
    rows: &[FindingRow],
    deps: &[DepRow],
    corpus: Option<&camerata_rules::RuleSet>,
    include_closed: bool,
) -> Vec<FixFacts> {
    #[cfg(test)]
    FIX_FOLDS.with(|n| n.set(n.get() + 1));
    let report = reviewed.report();
    let fixes = crate::review_tree::FixIndex::new(report.tree.as_ref(), &report.findings);
    let multi_repo = report.repos.len() > 1;
    let subs = subgroup_facts_with(reviewed, rows, deps, corpus, include_closed, &fixes);
    let mut by_fix: BTreeMap<String, Vec<SubgroupFacts>> = BTreeMap::new();
    for sub in subs {
        let id = if sub.fix_id.is_empty() {
            sub.id.clone()
        } else {
            sub.fix_id.clone()
        };
        by_fix.entry(id).or_default().push(sub);
    }
    // By id, so a large report does not walk every Fix for each Fix and each of its siblings (#683).
    let mut nodes: HashMap<&str, &crate::review_tree::FixNode> = HashMap::new();
    for n in fixes.fixes() {
        nodes.entry(n.id.as_str()).or_insert(n);
    }
    let mut rows_of: HashMap<&str, Vec<&RowPlaces>> = HashMap::new();
    let rows = rows.iter().map(|r| (&r.facts, &r.places));
    for (facts, places) in rows.chain(deps.iter().map(|d| (&d.facts, &d.places))) {
        let id = if facts.fix_id.is_empty() {
            &facts.group
        } else {
            &facts.fix_id
        };
        rows_of.entry(id).or_default().push(places);
    }
    let leads = super::fix_lead::leading_groups(reviewed, fixes.fixes(), corpus);
    let mut all: Vec<FixFacts> = by_fix
        .into_iter()
        .map(|(id, members)| {
            let node = nodes.get(id.as_str()).copied();
            let rows = rows_of.get(id.as_str()).map_or(&[][..], Vec::as_slice);
            let lead = leads.get(id.as_str()).map(|l| l.group.id.as_str());
            fold_fix(&id, members, lead, node, rows, multi_repo)
        })
        .collect();
    let named: HashMap<String, String> = all
        .iter()
        .map(|g| {
            (
                g.id.clone(),
                vocabulary::fix_named(&vocabulary::name_of_fix(&g.label, &g.rule_title), &g.id),
            )
        })
        .collect();
    let name_of = |id: &str| {
        named.get(id).cloned().unwrap_or_else(|| {
            // A Fix the list leaves out, for nothing is left to do there, has its name too.
            let name = leads
                .get(id)
                .map(|lead| lead.name(&super::fix_lead::client_label(lead.group)));
            vocabulary::fix_named(&name.unwrap_or_default(), id)
        })
    };
    // The same change in another repository, each named by its repository and what it fixes.
    for g in &mut all {
        g.siblings = nodes
            .get(g.id.as_str())
            .map_or(&[][..], |n| &n.siblings)
            .iter()
            .map(|sid| {
                let repo = nodes.get(sid.as_str()).map_or("", |o| o.repo.as_str());
                vocabulary::same_change_in(&name_of(sid), repo)
            })
            .collect();
    }
    // The tree says which Fixes share places. How many of its own a Fix shares is read from their
    // two lists, so a place that is accepted in one of them is none.
    let shares: Vec<Vec<String>> = {
        let to_do: HashMap<&str, &[SitePlace]> = all
            .iter()
            .map(|g| (g.id.as_str(), g.to_do_places.as_slice()))
            .collect();
        let shared_with = |g: &FixFacts, other: &str| {
            let n = shared_places(&g.to_do_places, to_do.get(other)?);
            (n > 0).then(|| vocabulary::shares_places_with(&name_of(other), n))
        };
        all.iter()
            .map(|g| {
                let pairs = nodes.get(g.id.as_str()).map_or(&[][..], |n| &n.shares);
                pairs
                    .iter()
                    .filter_map(|s| shared_with(g, &s.fix))
                    .collect()
            })
            .collect()
    };
    for (g, shares) in all.iter_mut().zip(shares) {
        g.shares = shares;
    }
    all
}

/// How many of the places `own` the other list holds too. A problem about a whole file is at every
/// line of it, so it is held by a list with any line of the file, and a line by a list with the
/// whole file.
///
/// The number is about the places of one Fix, so it is never above that Fix's own number of places
/// (#1801). The two Fixes of a pair may therefore each say another number: one whole-file place
/// stands against two lines of the file.
pub(crate) fn shared_places(own: &[SitePlace], other: &[SitePlace]) -> usize {
    let lines: HashSet<(&str, &str, usize)> = other
        .iter()
        .map(|(repo, path, line, _)| (repo.as_str(), path.as_str(), *line))
        .collect();
    let files: HashSet<(&str, &str)> = lines.iter().map(|(repo, path, _)| (*repo, *path)).collect();
    own.iter()
        .filter(|(repo, path, line, _)| {
            let (repo, path) = (repo.as_str(), path.as_str());
            if *line == 0 {
                files.contains(&(repo, path))
            } else {
                lines.contains(&(repo, path, *line)) || lines.contains(&(repo, path, 0))
            }
        })
        .collect::<HashSet<_>>()
        .len()
}

/// The Fixes of the plan, in plan order: the Fixes with something to fix that are fixes (see
/// [`super::sheets::fixes_with_problems`]). The Fix plan sheet and the ticket file are both this
/// list, so one ticket is one plan row.
pub(crate) fn plan_facts(
    reviewed: &ReviewedReport,
    rows: &[FindingRow],
    deps: &[DepRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<FixFacts> {
    let with_problems = super::sheets::fixes_with_problems(rows, deps);
    in_plan_order(
        fix_facts(reviewed, rows, deps, corpus, false)
            .into_iter()
            .filter(|g| with_problems.contains(&g.id))
            .collect(),
    )
}

/// `facts` in plan order, THE order of the package ([`crate::report_export::urgency`]): the three
/// things, the most serious problems, the Tasks and the tickets are read from it.
///
/// First, Next and Later stay the parts of the plan. Inside a part the most urgent problem of the
/// Fix that is still to do decides, then the number of its places, then its first place.
pub(crate) fn in_plan_order(mut facts: Vec<FixFacts>) -> Vec<FixFacts> {
    facts.sort_by_cached_key(|g| {
        (
            g.class,
            g.urgency,
            std::cmp::Reverse(g.to_do_places.len()),
            g.to_do_places.first().cloned(),
            g.id.clone(),
        )
    });
    facts
}

/// The hours of all critical work and of everything marked First, over the Fixes of the plan.
pub(crate) fn work_estimate<'a>(
    plan: impl Iterator<Item = &'a FixFacts>,
) -> crate::report_export::estimate::WorkEstimate {
    use crate::report_export::estimate::{hours_of_words, words, WorkEstimate};
    let fixes: Vec<_> = plan
        .map(|g| {
            (
                g.severity.eq_ignore_ascii_case("critical"),
                g.class == FixClass::Order(crate::review_tree::FixOrder::First),
                vocabulary::name_of_fix(&g.label, &g.rule_title),
                hours_of_words(&words(&g.effort)),
            )
        })
        .collect();
    WorkEstimate::of(&fixes)
}

/// What the PDF says of one Fix beyond the pattern: the rules it closes, its places and its effort
/// counted once. The top three reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PdfFixFacts {
    /// Whether the Fix is under First in the plan.
    pub first: bool,
    /// The rule ids the Fix closes, worst severity first.
    pub rules: Vec<String>,
    pub places: usize,
    pub effort: String,
    /// The position of the Fix in the plan, the one order of the package; none when nothing is
    /// left to do in it.
    pub rank: Option<usize>,
    pub severity: String,
    /// Why the Fix matters to the client's business. The only reason the PDF prints.
    pub why_business: String,
}

/// The escalated places as the PDF prints them, one entry for each place whatever the number of
/// rules at it. `rows` are all rows of the export.
fn escalated_places(rows: &[FindingRow]) -> Vec<crate::report_export::EscalatedSiteJson> {
    let mut by_place: BTreeMap<(String, String, usize), Vec<&FindingRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| !r.is_fp) {
        by_place
            .entry((r.repo.clone(), r.path.clone(), r.line))
            .or_default()
            .push(r);
    }
    let mut out = Vec::new();
    for (_, at) in by_place {
        if !at.iter().any(|r| r.facts.escalated) {
            continue;
        }
        // The row that heads the place: the worst severity, then the order the rows came in.
        let Some(head) = at
            .iter()
            .copied()
            .min_by_key(|r| severity_rank(&r.severity))
        else {
            continue;
        };
        // The rules are named by id in the PDF: a rule's title is a sentence, and a place can have
        // six of them.
        let mut rules: Vec<String> = Vec::new();
        let mut decisions: Vec<String> = Vec::new();
        for r in &at {
            // A row fitted to a library rule is named by that rule (#696).
            let rule = r.counted_rule_id().to_string();
            if !rules.contains(&rule) {
                rules.push(rule);
            }
            // The place's decision, without the fix order a row recommends (that is the Fix's):
            // "Confirmed by the reviewer", or that nobody decided it on its own.
            let state = r
                .disposition_label
                .split(" (")
                .next()
                .unwrap_or_default()
                .to_string();
            if !decisions.contains(&state) {
                decisions.push(state);
            }
        }
        // The fix written for this place (its head row's own), else the rule's, cut from the RAW
        // text so the code runs survive; `what_to_do` is the same runs as plain text. What another
        // rule asks for is not under this heading, but where the heading may be about that rule:
        // then both stand here and each names its problem (#1772).
        let what_to_do_segments = if head.fixes_in_doubt.is_empty() {
            crate::report_export::what_to_do_runs(head.own_fix_raw(), &head.severity, 2, 400)
        } else {
            crate::report_export::heading_fix::short_in_doubt(&head.fixes_in_doubt, &head.severity)
        };
        out.push(crate::report_export::EscalatedSiteJson {
            site_id: head.facts.site_id.clone(),
            place: vocabulary::place_text(&head.repo, &head.path, head.line),
            compared_line: at
                .iter()
                .find_map(|r| r.compared_with.as_ref().map(ComparedWith::text))
                .unwrap_or_default(),
            check_line: at
                .iter()
                .find_map(|r| Some(r.check()?.line(&r.severity)))
                .unwrap_or_default(),
            rules_line: format!("{}: {}", vocabulary::H_RULES, rules.join(", ")),
            what_to_do: crate::report_export::fix_text::join_plain(&what_to_do_segments),
            what_to_do_segments,
            effort: String::new(),
            estimate_line: String::new(),
            group: head.facts.group.clone(),
            fix_id: head.facts.fix_id.clone(),
            headline: head.headline.clone(),
            severity: title_case(&head.severity),
            repo: head.repo.clone(),
            path: head.path.clone(),
            line: head.line,
            rule_id: head.rule_id.clone(),
            rules,
            decision: decisions.join("; "),
            review_level: at
                .iter()
                .map(|r| r.facts.review_level.as_str())
                .max_by_key(|l| level_strength(l))
                .unwrap_or_default()
                .to_string(),
        });
    }
    out
}

/// The text for an escalated place that has none of its own and whose rule has none, always saying
/// whose it is: the text written for another place of the same rule in the same Fix, else the text
/// of another rule at this place. `None` when there is neither.
fn borrowed_fix(
    entry: &crate::report_export::EscalatedSiteJson,
    rows: &[FindingRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Option<String> {
    use crate::report_export::heading_fix as h;
    let here = |r: &FindingRow| {
        (r.repo.as_str(), r.path.as_str(), r.line)
            == (entry.repo.as_str(), entry.path.as_str(), entry.line)
    };
    let live = || rows.iter().filter(|r| !r.is_fp);
    live()
        .filter(|r| !here(r) && r.rule_id == entry.rule_id && r.facts.fix_id == entry.fix_id)
        .find_map(|r| {
            r.fix_specific_raw.as_ref()?;
            let text = r.own_fix_raw();
            (!text.trim().is_empty() && !h::is_written_for_another_place(text)).then(|| {
                h::written_for(&h::place_name(&r.repo, &r.path, r.line, r.multi_repo), text)
            })
        })
        .or_else(|| {
            live().filter(|r| here(r)).find_map(|r| {
                let text = Some(r.own_fix_raw()).filter(|t| !t.trim().is_empty())?;
                let name = own_name(r.counted_rule_id(), corpus).0;
                Some(if name == own_name(&entry.rule_id, corpus).0 {
                    h::for_another_problem(h::own_part(&name, text))
                } else {
                    h::for_another_rule(&name, text)
                })
            })
        })
}

/// What the PDF states from the reviewed report beyond its own row lists, worked out once from one
/// partition of the rows.
pub(crate) struct PdfSections {
    /// The escalated places with their decisions, worst first.
    pub escalated: Vec<crate::report_export::EscalatedSiteJson>,
    /// One pattern for each Fix.
    pub patterns: Vec<crate::report_export::PatternJson>,
    /// The Tasks, in the order of the first Fix of each in the plan (#690).
    pub tasks: Vec<crate::report_export::TaskLineJson>,
    /// Each upgrade to make as the PDF's Dependencies section prints it, in plan order (#1609).
    pub dependency_upgrades: Vec<String>,
    /// The facts of each Fix by id, for the top three.
    pub fixes: std::collections::HashMap<String, PdfFixFacts>,
    /// "Your conventions".
    pub conventions: crate::report_export::ConventionsSummaryJson,
    /// The scorecard, the rows the workbook's Start here sheet prints too.
    pub scorecard: Vec<crate::report_export::CategoryRowJson>,
    /// The hours of all critical work and of everything marked First.
    pub work: crate::report_export::estimate::WorkEstimate,
    /// How many critical Tasks are marked First for a critical Fix of theirs.
    pub critical_first: usize,
    /// The checks that can change a severity, for "After this report".
    pub checks: Option<crate::report_export::checks::ChecksJson>,
}

/// What the PDF prints from the reviewed report beyond the per-site sections (design 3B item 1):
/// the escalated places with their decisions, one pattern for each Fix, and the facts of each Fix
/// by id for the top three.
pub(crate) fn pdf_sections(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &std::collections::HashMap<String, String>,
) -> PdfSections {
    let (rows, deps) = super::partition_rows_for(reviewed, corpus, chosen_options, false);
    let mut escalated = escalated_places(&rows);
    // The plan first: it is the one order of the package, and every list below follows it.
    let plan_ordered = plan_facts(reviewed, &rows, &deps, corpus);
    let rank_of: HashMap<&str, usize> = plan_ordered
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let rank = |id: &str| rank_of.get(id).copied();
    let mut facts = fix_facts(reviewed, &rows, &deps, corpus, true);
    facts.sort_by_cached_key(|g| {
        (
            rank(&g.id).unwrap_or(usize::MAX),
            g.class,
            g.urgency,
            g.id.clone(),
        )
    });
    // The worst first, so the PDF's cap keeps the most serious, and inside a severity in the order
    // of the plan.
    escalated.sort_by_cached_key(|e| {
        (
            severity_rank(&e.severity.to_ascii_lowercase()),
            rank(&e.fix_id).unwrap_or(usize::MAX),
        )
    });
    let fact_of: HashMap<&str, &FixFacts> = facts.iter().map(|g| (g.id.as_str(), g)).collect();
    // What each escalated place's Fix asks of the reader, in two sentences, and its effort.
    for entry in &mut escalated {
        entry.effort = fact_of
            .get(entry.fix_id.as_str())
            .map(|g| g.effort.clone())
            .unwrap_or_default();
        entry.estimate_line = vocabulary::estimate_line(&entry.effort);
        // Neither the place nor its rule has a text: say whose text is printed, or that there is
        // none (#1772). From the RAW form, so the code runs survive and the cut never lands
        // inside a span.
        if entry.what_to_do.is_empty() {
            let text = borrowed_fix(entry, &rows, corpus)
                .unwrap_or_else(|| vocabulary::NO_FIX_WRITTEN.to_string());
            entry.what_to_do_segments =
                crate::report_export::what_to_do_runs(&text, &entry.severity, 2, 400);
            entry.what_to_do =
                crate::report_export::fix_text::join_plain(&entry.what_to_do_segments);
        }
    }
    let conventions = super::pdf_conventions_of(&rows, corpus);
    let scorecard = super::scorecard::scorecard_rows(reviewed, &rows, &deps, corpus);
    let by_id = facts
        .iter()
        .map(|g| {
            (
                g.id.clone(),
                PdfFixFacts {
                    first: rank(&g.id).is_some()
                        && g.class == FixClass::Order(crate::review_tree::FixOrder::First),
                    rules: g.rules.iter().map(|r| r.rule_id.clone()).collect(),
                    places: g.to_do_places.len(),
                    effort: g.effort.clone(),
                    rank: rank(&g.id),
                    severity: g.severity.clone(),
                    why_business: g.why_business.clone(),
                },
            )
        })
        .collect();
    // A Fix that holds only conventions, or only rules that could not be completed, is no fix: it
    // is not on the Fix plan sheet and has no line in the PDF.
    let with_problems = super::sheets::fixes_with_problems(&rows, &deps);
    // The Tasks of the plan (#690): the same rules the tickets and the Tasks sheet read, over the
    // Fixes in plan order so a Task takes its place from its first Fix.
    // It is the one list of Fixes of the plan the tickets, the Tasks sheet and the counts read.
    let work = work_estimate(plan_ordered.iter());
    let (tasks, critical_first, mut task_of) = {
        let plan: Vec<&FixFacts> = plan_ordered.iter().collect();
        let tasks = super::tasks::tasks_of(&plan);
        let task_of: std::collections::HashMap<String, String> = tasks
            .iter()
            .flat_map(|t| {
                t.fixes
                    .iter()
                    .map(|i| (plan[*i].id.clone(), t.id.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        let lines = tasks
            .iter()
            .map(|t| crate::report_export::TaskLineJson {
                task_id: t.id.clone(),
                title: t.title.clone(),
                severity: t.severity.clone(),
                area: t.area.clone(),
                fixes: t.fixes.len(),
                repos: t.repos.clone(),
                covers: vocabulary::task_covers(t.fixes.len(), t.places.len(), &t.repos),
                fix_order: vocabulary::fix_class_label(t.class).to_string(),
            })
            .collect::<Vec<_>>();
        let is_critical = |severity: &str| severity.eq_ignore_ascii_case("critical");
        let first = FixClass::Order(crate::review_tree::FixOrder::First);
        let critical_first = (tasks.iter())
            .filter(|t| t.class == first && is_critical(&t.severity))
            .filter(|t| {
                let fixes = t.fixes.iter().map(|i| plan[*i]);
                fixes
                    .into_iter()
                    .any(|g| g.class == first && is_critical(&g.severity))
            })
            .count();
        (lines, critical_first, task_of)
    };
    let dependency_upgrades = plan_ordered
        .iter()
        .filter_map(|g| {
            let note = g.upgrade.as_ref()?.note();
            let repo = if reviewed.report().repos.len() > 1 {
                super::tasks::repo_of(g)
            } else {
                String::new()
            };
            Some(vocabulary::upgrade_line(&repo, &g.label, &note))
        })
        .collect();
    let patterns = facts
        .into_iter()
        .filter(|g| with_problems.contains(&g.id))
        .map(|g| crate::report_export::PatternJson {
            task_id: task_of.remove(&g.id).unwrap_or_default(),
            repo: super::tasks::repo_of(&g),
            pointer: format!(
                "{}, see the All problems sheet, filter Fix id = {}",
                vocabulary::places_count(g.found_places.len()),
                g.id
            ),
            rules: g.rules.iter().map(|r| r.rule_id.clone()).collect(),
            area: g
                .category
                .split(", ")
                .next()
                .unwrap_or_default()
                .to_string(),
            name: if g.label.is_empty() {
                g.rule_title.clone()
            } else {
                g.label.clone()
            },
            is_dependency: g.is_dependency,
            upgrade: g.upgrade.as_ref().map(|u| u.json()),
            covers: g.covers,
            group: g.id,
            rule_id: g.rule_id,
            rule_title: g.rule_title,
            label: g.label,
            named_by_a_person: g.named_by_a_person,
            cause: g.cause,
            why_business: g.why_business,
            severity: g.severity,
            site_count: g.found_places.len(),
            to_do_places: g.to_do_places.len(),
            ignored_sites: g.ignored,
            review_levels: g.review_levels,
            escalated: g.escalated,
            effort: g.effort,
            fix: g.fix,
            worked_example: g.worked_example,
            folders: g.folders,
            fix_order: g.class,
        })
        .collect();
    PdfSections {
        checks: crate::report_export::checks::pdf_list(&rows),
        tasks,
        dependency_upgrades,
        escalated,
        patterns,
        fixes: by_id,
        conventions,
        scorecard,
        work,
        critical_first,
    }
}

#[cfg(test)]
mod tests;
