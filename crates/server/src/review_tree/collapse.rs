//! Collapse on mechanical identity only (design 3A.1, with amendment A1).
//!
//! Two rows collapse when ALL of these hold:
//!
//! 1. the same repo and path;
//! 2. the same rule family ([`super::mapping::family_of`]): the same native id, an external
//!    tool id the mapping assigns to that native rule, or the floor row for the same rule. An
//!    `AI-` id is never in a native family;
//! 3. the same place ([`same_place`]): the same resolved line, or lines within
//!    [`crate::ai_audit::SEMANTIC_MERGE_WINDOW`] where the snippets share a captured object or
//!    one contains the other. A row that was moved to where its quote starts is held to the line
//!    the model named as well, unless both have the same title.
//!
//! A check's row and the reviewer's row of the same rule are joined by the lines the reviewer names
//! as well ([`super::check_and_reviewer`]).
//!
//! The rules of one [`crate::one_speaker`] group count as one family here and nowhere else: they
//! judge the same code from another side. A place gets at most one row of a group, the earliest of
//! its order, and between two of its rules a row's whole line range counts as its place. Reading
//! order, triage and titles still go by [`super::mapping::family_of`].
//!
//! The surviving row takes the highest tier's text (deterministic floor, then the model, then an
//! external tool) and the maximum severity. Every collapsed source stays on the survivor in
//! [`FlaggedBy`] with its OWN path, line and site key (A1), so a decision on the survivor covers
//! the source by key and the Sites sheet can still list the source at its own line.
//!
//! Everything else that looks similar is NOT collapsed here: it is linked by the grouping pass.
//! A row held for review is never collapsed into an asserted one and an informational row is
//! never collapsed into a defect ([`crate::ai_audit::kinds_merge_compatible`]); two secrets are
//! one only when they are the same credential; and two problems that the finder wrote under two
//! titles stay two rows, and so do the engine's own row about a departing place and a problem of the
//! finder ([`crate::ai_audit::are_two_problems`]). When the engine's row is
//! one with the row of a check or a tool, the other one stays, because a ruling on the standard
//! removes the engine's.

use std::collections::HashMap;

use super::check_and_reviewer::join_checks_and_reviewers;
use super::mapping::{family_of, is_external_tool_row, ToolMap};
use super::types::FlaggedBy;
use crate::ai_audit::{
    are_two_problems, asserted_rank, cap_placeholder_severity, class_rank, confidence_rank,
    dedup_snippet_key, finding_class, finding_origin, inherit_fix, is_placeholder_secret_row,
    is_secret_rule, kind_actionability_rank, kinds_merge_compatible, record_severity_adjustment,
    same_credential, same_snippet, severity_rank, shared_captured_object, told_alike, told_line,
    Origin, MIN_MERGE_SNIPPET, OUTLIER_REASONS_CAPTURE, SEMANTIC_MERGE_WINDOW, STAGE1_CAPTURE,
};
use crate::conventions::{is_engine_departure, is_the_finders_problem, row_range};
use crate::onboard::evidence_check::{
    is_marked_model_written, EVIDENCE_UNVERIFIED_CAPTURE, EVIDENCE_UNVERIFIED_SITES_CAPTURE,
};
use crate::onboard::Finding;
use crate::one_speaker::speaker;

/// The family a row is collapsed in.
fn collapse_family(f: &Finding, tools: &ToolMap) -> String {
    let family = family_of(f, tools);
    match speaker(&family) {
        Some(s) => s.group.to_string(),
        None => family,
    }
}

/// How many later rows one row is compared with inside its window. A pile of more rows than this
/// on a handful of adjacent lines is not a real report; the cap only keeps a hostile one linear.
/// A missed comparison can only leave two rows apart, never fuse two that should not be.
const MAX_FOLLOWERS: usize = 64;

/// One row that was collapsed, for the stage's accounting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollapsedRow {
    /// The rule id the collapsed row was flagged under.
    pub rule_id: String,
    /// The rule id of the row it was collapsed into.
    pub into_rule_id: String,
    /// The place of the collapsed row in the list that went in, and that of the row it was
    /// collapsed into.
    pub from: usize,
    pub into: usize,
}

/// What [`collapse_identical`] returns. `rows_in == rows.len() + collapsed.len()`, always.
#[derive(Debug, Clone, Default)]
pub struct CollapseOutcome {
    pub rows: Vec<Finding>,
    pub collapsed: Vec<CollapsedRow>,
}

impl CollapseOutcome {
    /// The ledger accounting of the stage: one merge entry per collapsed row.
    pub fn accounting(&self) -> crate::scan_ledger::StageAccounting {
        let mut acc = crate::scan_ledger::StageAccounting::default();
        for c in &self.collapsed {
            acc.push_merge(c.rule_id.clone(), c.into_rule_id.clone());
        }
        acc
    }
}

/// Set [`Finding::located`] for every row: the row cites real code present in its file (a
/// presence-type violation) rather than a description. The merge pass used to compute it as a
/// side effect; the informational-bucketing predicate reads it. A row whose path has no content
/// in `files` is not located.
pub fn mark_located(findings: &mut [Finding], files: &[(String, String)]) {
    let by_path: HashMap<&str, &str> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    for f in findings.iter_mut() {
        let snippet = f.snippet.trim();
        f.located = f.line != 0
            && snippet.len() >= MIN_MERGE_SNIPPET
            && by_path
                .get(f.path.as_str())
                .is_some_and(|c| c.contains(snippet));
    }
}

/// A union-find over row indices. The root of a set is always its LOWEST index, so a component's
/// identity does not depend on the order unions were made in.
#[derive(Debug)]
pub(super) struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    pub(super) fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    pub(super) fn find(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    pub(super) fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return;
        }
        let (low, high) = if ra < rb { (ra, rb) } else { (rb, ra) };
        self.parent[high] = low;
    }
}

/// Whether a row may collapse at all: it cites a real line of real code, and it is not an
/// informational statement (those are one per rule by construction and are never fused). A row
/// about all calls of a kind stands at its first one, and says nothing about another row there.
fn eligible(f: &Finding) -> bool {
    f.all_calls.is_none() && f.line != 0 && f.located && kind_actionability_rank(f) != 0
}

/// Condition 3 of 3A.1 (the one the repeatability pass shares): the same resolved line, or lines
/// within the window where the snippets share a captured object or one contains the other.
pub fn same_place(a: &Finding, b: &Finding) -> bool {
    same_place_at(a, a.line, b, b.line)
}

/// [`same_place`] with `a` at `line_a` and `b` at `line_b`.
fn same_place_at(a: &Finding, line_a: usize, b: &Finding, line_b: usize) -> bool {
    if a.repo != b.repo || a.path != b.path || line_a == 0 || line_b == 0 {
        return false;
    }
    if line_a == line_b {
        return true;
    }
    if line_a.abs_diff(line_b) > SEMANTIC_MERGE_WINDOW {
        return false;
    }
    if shared_captured_object(a, b) {
        return true;
    }
    // Two rows that cite no code prove nothing about being the same site, so an empty snippet
    // is never "contained" in anything.
    let (ka, kb) = (dedup_snippet_key(&a.snippet), dedup_snippet_key(&b.snippet));
    !ka.is_empty() && !kb.is_empty() && same_snippet(&ka, &kb)
}

/// Whether two rows of one family are mechanically the same site.
fn identical(a: &Finding, b: &Finding) -> bool {
    if !kinds_merge_compatible(a, b) || !same_place(a, b) {
        return false;
    }
    // Two findings of one function often both quote all of it. So of two rows the model wrote, only
    // the line it named or the title says that they are one when a quote has several lines or moved
    // a row. The row of a check has a title of its own, so there the place the model named decides.
    let moved = told_line(a) != a.line || told_line(b) != b.line;
    let long_quote = [a, b].iter().any(|f| f.snippet.trim().contains('\n'));
    if (moved || long_quote) && !told_alike(a, b) {
        let both_told = is_marked_model_written(a) && is_marked_model_written(b);
        if both_told || (moved && !same_place_at(a, told_line(a), b, told_line(b))) {
            return false;
        }
    }
    // Two secrets are one finding only when they are the same credential: "both are a leaked
    // secret" and "a few lines apart" prove nothing, and a collapse lets one decision dispose of
    // both.
    if is_secret_rule(&a.rule_id) && is_secret_rule(&b.rule_id) && !same_credential(a, b) {
        return false;
    }
    true
}

/// Whether two rows are about one place because they come from one [`crate::one_speaker`] group
/// and `b` starts inside the lines `a` covers. `a` is the earlier of the two. They come from two
/// rules of the group, or from one rule that a pattern check and the model both report: the model
/// names the whole function and the check the call in it. Two rows of one rule from one reviewer
/// are two statements and stay two rows.
fn group_rules_overlap(a: &Finding, b: &Finding) -> bool {
    let (Some(rule_a), Some(rule_b)) = (speaker(&a.rule_id), speaker(&b.rule_id)) else {
        return false;
    };
    rule_a.group == rule_b.group
        && (rule_a.position != rule_b.position || tier_rank(a) != tier_rank(b))
        && b.line <= row_range(a).1
        && kinds_merge_compatible(a, b)
}

/// The rule of its [`crate::one_speaker`] group a row stands for, as one bit. Rows of two groups
/// are never compared, so the bits of one group are enough.
fn group_bit(f: &Finding) -> u8 {
    speaker(&f.rule_id).map_or(0, |s| 1 << s.position)
}

/// Which tier produced a row, for choosing whose text survives: the deterministic floor (3), the
/// model (2), an external tool (1).
fn tier_rank(f: &Finding) -> u8 {
    if is_external_tool_row(f) {
        1
    } else if finding_origin(f) == Origin::Deterministic {
        3
    } else {
        2
    }
}

type SurvivorRank = (u8, u8, u8, u8, u8, u8, u8, u8, u8, usize);

/// The ranking that picks the survivor of a collapse; higher wins. The same keys as the primary of
/// a sub-group, with the design's tier order (floor, model, tool) in the place of origin.
/// Between the rules of one [`crate::one_speaker`] group their order decides before any tier does. The
/// engine's own row about a departing place comes after every other row of its rule: a ruling on the
/// standard removes it, and what a check or a tool found must not go with it.
fn survivor_rank(f: &Finding, index: usize, total: usize) -> SurvivorRank {
    (
        kind_actionability_rank(f),
        asserted_rank(f),
        speaker(&f.rule_id).map_or(0, |s| u8::MAX - s.position as u8),
        u8::from(!is_engine_departure(f)),
        u8::from(!is_placeholder_secret_row(f)),
        class_rank(finding_class(f)),
        tier_rank(f),
        severity_rank(&f.severity),
        confidence_rank(f.confidence.as_deref()),
        total - index,
    )
}

/// A collapse must never launder a row the evidence check held: when a collapsed source carries
/// the evidence-unverified mark and the survivor does not, the survivor takes the mark and names
/// the source's site, so it stays held. A survivor already marked names the extra sites too.
fn carry_evidence_marks(survivor: &mut Finding, sources: &[Finding]) {
    if sources.is_empty() {
        return;
    }
    let mut sites: Vec<String> = survivor
        .captures
        .get(EVIDENCE_UNVERIFIED_SITES_CAPTURE)
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default();
    for src in sources {
        let own = format!("{}:{}", src.path, src.line);
        if !sites.contains(&own) {
            sites.push(own);
        }
        if let Some(listed) = src.captures.get(EVIDENCE_UNVERIFIED_SITES_CAPTURE) {
            for l in listed.lines() {
                if !sites.iter().any(|s| s == l) {
                    sites.push(l.to_string());
                }
            }
        }
    }
    if !survivor.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE) {
        let reason = sources[0]
            .captures
            .get(EVIDENCE_UNVERIFIED_CAPTURE)
            .cloned()
            .unwrap_or_default();
        survivor
            .captures
            .insert(EVIDENCE_UNVERIFIED_CAPTURE.to_string(), reason);
    }
    survivor.captures.insert(
        EVIDENCE_UNVERIFIED_SITES_CAPTURE.to_string(),
        sites.join("\n"),
    );
}

/// A collapse must never leave the survivor unrated for a site stage 1 rated: the deterministic
/// row often wins the survivor slot over the model row, and only the model row was rated. The
/// survivor takes the stage 1 verdict and the outlier reasons of a collapsed source when it has
/// none of its own; one it already has is never replaced.
fn carry_stage1_record(survivor: &mut Finding, source: &Finding) {
    for key in [STAGE1_CAPTURE, OUTLIER_REASONS_CAPTURE] {
        if survivor.captures.contains_key(key) {
            continue;
        }
        if let Some(value) = source.captures.get(key) {
            survivor.captures.insert(key.to_string(), value.clone());
        }
    }
}

/// Collapse every set of mechanically identical rows into one row, keeping every source in
/// [`Finding::flagged_by`]. Pure and linear: rows are bucketed by repo, path and rule family
/// first, and only compared inside a line window. The output keeps the input's order (a survivor
/// stays where it was); `rows.len() + collapsed.len() == findings.len()`.
pub fn collapse_identical(findings: Vec<Finding>, tools: &ToolMap) -> CollapseOutcome {
    collapse(findings, tools, None)
}

/// [`collapse_identical`] with the files the rows are about, so a reviewer's row whose quote runs
/// over several lines can be looked up before it is joined to a check's row.
pub fn collapse_identical_in(
    findings: Vec<Finding>,
    tools: &ToolMap,
    files: &[(String, String)],
) -> CollapseOutcome {
    collapse(findings, tools, Some(files))
}

fn collapse(
    mut findings: Vec<Finding>,
    tools: &ToolMap,
    files: Option<&[(String, String)]>,
) -> CollapseOutcome {
    let n = findings.len();
    // What each row would be named had it stayed a row, taken before anything is folded.
    let keys = crate::inspections::site_keys_of(&findings);
    findings.iter_mut().for_each(cap_placeholder_severity);

    let mut buckets: HashMap<(String, String, String), Vec<usize>> = HashMap::new();
    for (i, f) in findings.iter().enumerate() {
        if eligible(f) {
            buckets
                .entry((f.repo.clone(), f.path.clone(), collapse_family(f, tools)))
                .or_default()
                .push(i);
        }
    }
    let mut uf = UnionFind::new(n);
    // Which rules of a group each component holds, kept at its root.
    let mut held: Vec<u8> = findings.iter().map(group_bit).collect();
    let mut alone: Vec<bool> = vec![true; n];
    // The problems of the finder and the engine's departure rows in each component, kept at its root.
    // Two that say different things never become one row, also not through a third row at the place.
    let mut problems: Vec<Vec<usize>> = (findings.iter().enumerate())
        .map(|(i, f)| {
            Vec::from_iter((is_the_finders_problem(f) || is_engine_departure(f)).then_some(i))
        })
        .collect();
    let two_rows = |p: usize, q: usize| are_two_problems(&findings[p], &findings[q]);
    for members in buckets.values_mut() {
        if members.len() < 2 {
            continue;
        }
        members.sort_by_key(|&i| (findings[i].line, i));
        for (k, &a) in members.iter().enumerate() {
            for &b in members[k + 1..].iter().take(MAX_FOLLOWERS) {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::CollapseFollower);
                let near = findings[b].line.abs_diff(findings[a].line) <= SEMANTIC_MERGE_WINDOW;
                let covered = held[a] != 0 && findings[b].line <= row_range(&findings[a]).1;
                if !near && !covered {
                    break;
                }
                let (root_a, root_b) = (uf.find(a), uf.find(b));
                if root_a == root_b {
                    continue;
                }
                // A row about a whole function may cover two places of one other rule. It joins
                // the first of them and never makes one row of both. Two rows of one rule become
                // one only while neither stands for a second place.
                let overlap = (held[root_a] & held[root_b] == 0
                    || (alone[root_a] && alone[root_b]))
                    && group_rules_overlap(&findings[a], &findings[b]);
                let joins = (near && identical(&findings[a], &findings[b])) || overlap;
                let holds_two = || {
                    (problems[root_a].iter())
                        .any(|&p| (problems[root_b].iter()).any(|&q| two_rows(p, q)))
                };
                if joins && !holds_two() {
                    let both = held[root_a] | held[root_b];
                    uf.union(a, b);
                    let (root, folded) = (root_a.min(root_b), root_a.max(root_b));
                    let moved = std::mem::take(&mut problems[folded]);
                    problems[root].extend(moved);
                    held[root] = both;
                    alone[root] = false;
                }
            }
        }
    }

    join_checks_and_reviewers(&findings, files, &mut uf);

    // Components with more than one member, by root.
    let mut components: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let root = uf.find(i);
        components.entry(root).or_default().push(i);
    }
    let mut survivor_of: HashMap<usize, usize> = HashMap::new(); // member index -> survivor index
    let mut folded: HashMap<usize, Vec<usize>> = HashMap::new(); // survivor index -> sources
    for members in components.values() {
        if members.len() < 2 {
            continue;
        }
        let survivor = members
            .iter()
            .copied()
            .max_by_key(|&i| survivor_rank(&findings[i], i, n))
            .unwrap_or(members[0]);
        let mut sources: Vec<usize> = members.iter().copied().filter(|&i| i != survivor).collect();
        sources.sort_unstable();
        for &s in &sources {
            survivor_of.insert(s, survivor);
        }
        folded.insert(survivor, sources);
    }

    let mut rows: Vec<Finding> = Vec::with_capacity(n - survivor_of.len());
    let mut collapsed: Vec<CollapsedRow> = Vec::with_capacity(survivor_of.len());
    let mut sources_taken: Vec<Option<Finding>> = findings.into_iter().map(Some).collect();
    for i in 0..n {
        if survivor_of.contains_key(&i) {
            continue;
        }
        let Some(mut row) = sources_taken[i].take() else {
            continue;
        };
        if let Some(sources) = folded.get(&i) {
            let max_severity = std::iter::once(row.severity.clone())
                .chain(
                    sources
                        .iter()
                        .filter_map(|&s| sources_taken[s].as_ref())
                        // The engine's own row at a place that is always wrong starts at the highest
                        // severity the rule can mean. An asserted row on the line rated the place.
                        .filter(|f| {
                            !(crate::conventions::is_wrong_way_row(f)
                                && crate::conventions::gives_way_to(&row, f))
                        })
                        .map(|f| f.severity.clone()),
                )
                .max_by_key(|s| severity_rank(s))
                .unwrap_or_else(|| row.severity.clone());
            let mut donor: Option<Finding> = None;
            let mut folded_rows: Vec<Finding> = Vec::new();
            // Taken before any stage 1 record is carried over: a survivor nobody doubted stays
            // undoubted when it takes a folded source's record.
            let survivor_undoubted = crate::follow_reviewers::reviewer_doubt(&row).is_none();
            for &s in sources {
                let Some(src) = sources_taken[s].take() else {
                    continue;
                };
                collapsed.push(CollapsedRow {
                    rule_id: src.rule_id.clone(),
                    into_rule_id: row.rule_id.clone(),
                    from: s,
                    into: i,
                });
                row.flagged_by.push(FlaggedBy {
                    rule_id: src.rule_id.clone(),
                    tool: src.preview_tool.clone(),
                    site_key: keys[s].clone(),
                    path: src.path.clone(),
                    line: src.line,
                });
                row.flagged_by.extend(src.flagged_by.iter().cloned());
                if src.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE) {
                    folded_rows.push(src.clone());
                }
                carry_stage1_record(&mut row, &src);
                super::check_and_reviewer::carry_words(&mut row, &src);
                crate::ai_audit::note_sure_twin(&mut row, &src);
                crate::ai_audit::carry_reason_of_a_place(&mut row, &src);
                // A source nobody doubted folded into a doubted survivor, or a survivor nobody
                // doubted that took a doubted source's record, makes the row undoubted for
                // severity (the raise below stands) and holds it (R-7).
                if survivor_undoubted || crate::follow_reviewers::reviewer_doubt(&src).is_none() {
                    crate::follow_reviewers::mark_undoubted_source_folded(&mut row);
                }
                crate::follow_reviewers::hold_partly_doubted(&mut row);
                if donor.is_none() && src.fix_specific.is_some() {
                    donor = Some(src);
                }
            }
            carry_evidence_marks(&mut row, &folded_rows);
            if severity_rank(&max_severity) > severity_rank(&row.severity) {
                let from = row.severity.clone();
                record_severity_adjustment(
                    &mut row,
                    &from,
                    &max_severity,
                    "a row collapsed into this one at the same place was rated higher",
                );
                row.severity = max_severity;
            }
            if row.fix_specific.is_none() {
                if let Some(donor) = &donor {
                    inherit_fix(&mut row, donor);
                }
            }
            crate::onboard::redact::redact_finding(&mut row);
        }
        rows.push(row);
    }
    CollapseOutcome { rows, collapsed }
}
