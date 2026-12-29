//! The Place (D2, rulings R-6a to R-6d): one review row for each exact (repo, path, line).
//!
//! Rows of different rule families never share a sub-group, so one committed secret that six
//! rules flag at the same line is six rows under six rule nodes. The place is the key the
//! escalation slot (R-1), the All problems sheet and the `same_line` duplicate link already agree
//! on; this module makes it the key of the review row too.
//!
//! # The rule
//!
//! * A place is the exact (repo, path, line) of a PROBLEM row: a defect, a departure or a row with
//!   no kind. A convention, a not-assessed statement, a row the engine threw out and a suppressed
//!   row are never carried and never carry. Line 0 (the whole file) is a place of its own.
//! * The row at the place with the highest `primary_rank` is its carrier; the others are carried
//!   and listed on it as "Also matches". Nothing merges across lines.
//! * No row is removed, hidden or re-severed. The carrying is a ledger block
//!   ([`PlaceMergeBlock`]), never a `merged_into` decision record: the reviewer's place decision
//!   (`place:<id>`) is what the decision log shows.
//!
//! Like the Fixes, the places are worked out ONCE from the rows and the tree alone, never from a
//! decision, so a place id is the same before, during and after the review. Only places with two
//! or more rows are stored.
//!
//! # One grouping, one class (#285)
//!
//! [`group_by_place`] is the one producer-side function that groups rows into places: the
//! counts, the PDF's grid, All problems, the stored places, the ledger block and the "three
//! things" box all go through it. The release gate keeps its own copy on purpose
//! (`release_gate/counts_check.rs`): a check that calls the code it checks proves nothing.
//!
//! # One list of places, and every number is its length (#1772)
//!
//! [`place_list`] is the one function that says at which places a rule, a fix, a group or a task
//! stands. It reads the rows as they stand ([`RowPlaces`]: where a row is, from
//! `Finding::places`, and what a ruling made of it) with one of two filters, [`Listed::Found`]
//! and [`Listed::ToDo`]. Every number of places the package prints is the length of such a list,
//! and the glossary says which of the two a column uses.
//!
//! [`FixClass`] is the one class of a place and of a Fix. A place takes it from its rows
//! ([`class_of_place`], a held row first), a Fix from its places ([`class_of_fix`], a place for
//! action first).
//!
//! # Open and to do
//!
//! * A row is **open** while no closing ruling (False positive or Ignored) stands on it; open
//!   decides which row heads a place ([`PlaceNode::head`]), never whether there is work left.
//! * A row is **to do** while its change is still to make: it is a problem and no reviewer's
//!   acceptance, baseline record or waiver covers it and it is no open question that still waits
//!   for a decision ([`super::questions`], `xlsx_export::sheets::row_is_to_do`); to do
//!   decides what the Fix plan, the tickets and the counts of Fixes list.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::{is_thrown_out_id, ReviewTree};
use crate::ai_audit::primary_rank;
use crate::onboard::{Finding, SitePlace};
use camerata_api_types::decisions::Decision;

/// The id prefix of a node-scope decision on a place (`place:<id>`).
pub const PLACE_PREFIX: &str = camerata_api_types::decisions::PLACE_PREFIX;

/// The ledger stage name of the carrying.
pub const PLACE_MERGE_STAGE: &str = "place-merge";

/// One place with two or more problem rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceNode {
    /// Twelve hex digits of the repo, path and line: the same for the same place on every run,
    /// whichever row carries it.
    pub id: String,
    pub repo: String,
    pub path: String,
    /// 1-based; 0 is the whole file.
    pub line: usize,
    /// The site key of the row that heads the place.
    pub carrier: String,
    /// Every site key at the place, the carrier first, then by descending `primary_rank`.
    pub members: Vec<String>,
    /// Every rule id of the members, sorted.
    pub rules: Vec<String>,
    /// The Fixes the members are in, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fix_ids: Vec<String>,
}

impl PlaceNode {
    /// The node-scope decision id of this place.
    pub fn node_id(&self) -> String {
        format!("{PLACE_PREFIX}{}", self.id)
    }

    /// The site keys the place carries (every member but the carrier).
    pub fn carried(&self) -> impl Iterator<Item = &str> {
        self.members.iter().skip(1).map(String::as_str)
    }

    /// The row that heads the place (#333): a row is open while no closing ruling (False positive
    /// or Ignored) stands on it, whatever is still to do there, and the head is the first open one.
    ///
    /// The ONE meaning every surface reads: the stored carrier while it is open, else the first
    /// member, in the place's own order (best first), with no closing ruling (the promoted row).
    /// When every member is closed the stored carrier heads it. `is_closed` says whether a member
    /// stands under a closing ruling (False positive or Ignored).
    ///
    /// The review view asks it about the decisions as they stand, the decision route asks it when
    /// a ruling is made, and the package records the answer the route got as the ruling's
    /// `carrier` ([`Self::head_when`]), which the release gate reads.
    pub fn head(&self, is_closed: &dyn Fn(&str) -> bool) -> &str {
        if !is_closed(&self.carrier) {
            return &self.carrier;
        }
        self.members
            .iter()
            .find(|m| !is_closed(m))
            .unwrap_or(&self.carrier)
    }

    /// [`Self::head`] under `records`, every decision record of the project in the order they
    /// were written: a member is closed when its latest live site-level record closes it.
    pub fn head_under(&self, records: &[Decision]) -> &str {
        let live = camerata_api_types::decisions::live_by_key(records);
        self.head(&|m: &str| {
            live.get(m)
                .and_then(|list| list.last())
                .is_some_and(|d| d.state.is_closing())
        })
    }

    /// The row that headed the place when `history[at]` was written: [`Self::head_under`] the
    /// records written before it, each as it stood then (a record revoked later was still live).
    /// `history` is every record, revoked ones included, in the order they were written.
    ///
    /// Revocation times are kept to the second, so a record revoked in the same second as the
    /// ruling is read as still live then: an undo right after a ruling is far more common than an
    /// undo in the second before one, and reading it the other way would make the gate refuse a
    /// ruling the route accepted (it reads the head as the row the undo reopened).
    pub fn head_when(&self, history: &[Decision], at: usize) -> &str {
        let Some(ruling) = history.get(at) else {
            return self.head_under(history);
        };
        let then: Vec<Decision> = history[..at]
            .iter()
            .filter(|d| {
                d.revoked_at
                    .as_deref()
                    .is_none_or(|t| t >= ruling.decided_at.as_str())
            })
            .map(|d| Decision {
                revoked_at: None,
                ..d.clone()
            })
            .collect();
        self.head_under(&then)
    }
}

/// The carrying as the ledger records it: problem rows in equal places out plus rows carried.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceMergeBlock {
    pub stage: String,
    pub rows_in: usize,
    pub places_out: usize,
    pub carried: usize,
}

impl PlaceMergeBlock {
    /// Rows in equals places out plus rows carried.
    pub fn is_integral(&self) -> bool {
        self.rows_in == self.places_out + self.carried
    }

    /// The block for the problem rows of `findings` and the multi-row `places` among them.
    pub fn of(findings: &[Finding], places: &[PlaceNode]) -> Self {
        let rows: Vec<&Finding> = findings
            .iter()
            .filter(|f| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                is_place_row(f)
            })
            .collect();
        let places_out = group_by_place(rows.iter().copied(), |&f| finding_place_key(f)).len();
        Self {
            stage: PLACE_MERGE_STAGE.to_string(),
            rows_in: rows.len(),
            places_out,
            carried: places
                .iter()
                .map(|p| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    p.members.len() - 1
                })
                .sum(),
        }
    }
}

/// The package a dependency advisory row is about (`name` of the snippet `name@version`), and
/// empty for any other row. A lockfile is one file but holds many packages, so the place of an
/// advisory row is its package in its lockfile, not the whole lockfile (#610).
pub fn place_subject(f: &Finding) -> &str {
    place_subject_of(&f.rule_id, f.line, &f.snippet)
}

/// [`place_subject`] from the three facts it reads, for the export rows that carry no [`Finding`].
pub fn place_subject_of<'a>(rule_id: &str, line: usize, snippet: &'a str) -> &'a str {
    if line == 0 && rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID {
        snippet.rsplit_once('@').map_or("", |(name, _)| name)
    } else {
        ""
    }
}

/// The place key ([`place_key`]) of an engine row.
fn finding_place_key(f: &Finding) -> PlaceKey<'_> {
    place_key(&f.repo, &f.path, f.line, &f.rule_id, place_subject(f))
}

/// The id of the place (`repo`, `path`, `line`).
pub fn place_id_of(repo: &str, path: &str, line: usize) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(format!("{repo}\n{path}\n{line}").as_bytes())
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether a row says something is wrong at its place (a defect, a departure, or a row with no
/// kind), as opposed to an observation.
fn is_problem(f: &Finding) -> bool {
    use camerata_api_types::audit::FindingKind;
    matches!(
        f.kind,
        None | Some(FindingKind::Defect) | Some(FindingKind::Deviation(_))
    )
}

/// Whether the engine's own state makes `f` a row that can carry or be carried: a problem, with a
/// site key, active, not thrown out.
pub fn is_place_row(f: &Finding) -> bool {
    is_problem(f)
        && !f.site_key.is_empty()
        && !crate::finding_status::is_suppressed(&f.status)
        && !crate::engine_discard::is_discarded(f)
        && !f.group_path.iter().any(|g| is_thrown_out_id(g))
}

/// The places with two or more problem rows of `findings`, sorted by (repo, path, line). Pure and
/// deterministic. Run it after the Fixes: each place lists the Fixes of its rows.
pub fn merge_places(tree: &ReviewTree, findings: &[Finding]) -> Vec<PlaceNode> {
    merge_places_where(tree, findings, &|_| false)
}

/// [`merge_places`] with one more way to leave a row out: `excluded` says a row is not a problem
/// (an export that knows the reviewer's false positives passes them here).
pub fn merge_places_where(
    tree: &ReviewTree,
    findings: &[Finding],
    excluded: &dyn Fn(&Finding) -> bool,
) -> Vec<PlaceNode> {
    let n = findings.len();
    // THE grouping ([`group_by_place`]), the key `places_of` uses: a whole-file problem (line 0)
    // is a place of its own rule. The stored places are the groups of two or more rows, in key
    // order.
    let mut groups = group_by_place(
        findings.iter().enumerate().filter(|(_, f)| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            is_place_row(f) && !excluded(f)
        }),
        |&(_, f)| finding_place_key(f),
    );
    groups.retain(|(_, rows)| rows.len() > 1);
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    groups
        .into_iter()
        .map(|((repo, path, line, rule), rows)| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            let mut rows: Vec<usize> = rows
                .into_iter()
                .map(|(i, _)| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    i
                })
                .collect();
            // Best first; the earliest row on a tie (`primary_rank` ends on that).
            rows.sort_by_key(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                std::cmp::Reverse(primary_rank(&findings[i], n, i))
            });
            lead_beside_added(&mut rows, findings);
            let rules: BTreeSet<String> = rows
                .iter()
                .map(|&i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    findings[i].rule_id.clone()
                })
                .collect();
            let fix_ids: BTreeSet<String> = rows
                .iter()
                .filter_map(|&i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    let f = &findings[i];
                    f.group_path
                        .get(2)
                        .and_then(|sub| tree.fix_of_row(sub, &f.repo, &f.site_key))
                })
                .map(|fx| fx.id.clone())
                .collect();
            let members: Vec<String> = rows
                .iter()
                .map(|&i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    findings[i].site_key.clone()
                })
                .collect();
            PlaceNode {
                // A whole-file place is told apart from the others in its file by its rule.
                id: if line == 0 {
                    place_id_of(repo, &format!("{path}\n{rule}"), line)
                } else {
                    place_id_of(repo, path, line)
                },
                repo: repo.to_string(),
                path: path.to_string(),
                line,
                carrier: members[0].clone(),
                members,
                rules: rules.into_iter().collect(),
                fix_ids: fix_ids.into_iter().collect(),
            }
        })
        .collect()
}

/// Which row heads a place where the reviewer added a finding under the rule of the leading row:
/// the more severe one, then the one the inspection found and the reviewer may have edited, and
/// only then the added one. The rank that orders the engine's own rows does not know a row a person
/// wrote, and would put it in front of a row they renamed. The table and the package read the same
/// head, and the package names the other rows of the place in full.
fn lead_beside_added(rows: &mut Vec<usize>, findings: &[Finding]) {
    use crate::report_export::overlay::is_added_by_reviewer;
    let Some(&first) = rows.first() else { return };
    let same_rule = |i: &usize| findings[*i].rule_id == findings[first].rule_id;
    if !rows
        .iter()
        .any(|i| same_rule(i) && is_added_by_reviewer(&findings[*i]))
    {
        return;
    }
    let lead = rows
        .iter()
        .enumerate()
        .filter(|(_, i)| same_rule(i))
        .min_by_key(|(at, i)| {
            let f = &findings[**i];
            (severity_order(&f.severity), is_added_by_reviewer(f), *at)
        })
        .map(|(at, _)| at);
    if let Some(at) = lead {
        let row = rows.remove(at);
        rows.insert(0, row);
    }
}

impl ReviewTree {
    /// Work the places out again from `findings` and store them. Returns what the ledger records.
    pub fn refresh_places(&mut self, findings: &[Finding]) -> PlaceMergeBlock {
        self.places = merge_places(self, findings);
        PlaceMergeBlock::of(findings, &self.places)
    }

    /// Whether the stored places are not the ones `findings` give today. A tree sealed before the
    /// per-rule key for a whole-file place stores one place for a file whatever the rules that
    /// flag it; the places are worked out from the rows and the tree alone, so a stored list that
    /// differs from the fresh one is old and is worked out again on load.
    pub fn places_are_stale(&self, findings: &[Finding]) -> bool {
        merge_places(self, findings) != self.places
    }

    /// The carrying as the ledger records it: the problem rows in, the stored places out.
    pub fn place_merge_block(&self, findings: &[Finding]) -> PlaceMergeBlock {
        PlaceMergeBlock::of(findings, &self.places)
    }

    /// The place with this id, or `place:<id>`.
    pub fn place(&self, id: &str) -> Option<&PlaceNode> {
        let bare = id.strip_prefix(PLACE_PREFIX).unwrap_or(id);
        self.places.iter().find(|p| p.id == bare)
    }

    /// The stored place a site key is a member of.
    pub fn place_of_key(&self, key: &str) -> Option<&PlaceNode> {
        self.places
            .iter()
            .find(|p| p.members.iter().any(|m| m == key))
    }
}

/// The places of a report as an export reads them: the tree's stored places when it has any, else
/// worked out here from the rows (a report stored before places existed).
pub fn places_for(tree: Option<&ReviewTree>, findings: &[Finding]) -> Vec<PlaceNode> {
    let Some(tree) = tree else {
        return merge_places(&ReviewTree::default(), findings);
    };
    if tree.places.is_empty() {
        merge_places(tree, findings)
    } else {
        tree.places.clone()
    }
}

// ── The one list of places (#1772) ─────────────────────────────────────────────────────────

/// What the reviewer, a baseline record or a waiver made of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The row names no problem: a followed convention, a check that could not be completed.
    NoProblem,
    RuledOut,
    /// An accepted risk, by the reviewer, the baseline or a waiver.
    Accepted,
    /// An open question nobody settled: a problem found, and no change to make yet
    /// ([`super::questions`]).
    Question,
    ToDo,
}

/// Which rows a list of places takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    /// Every open problem, accepted risks included.
    Found,
    /// The problems that are still to fix: without the accepted ones and the open questions.
    ToDo,
}

/// A row as [`place_list`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowPlaces {
    /// Where the row is (`Finding::places`), its own place first.
    pub at: Vec<SitePlace>,
    pub standing: Standing,
}

/// THE list of places of `rows`, whatever they have in common (a rule, a fix, a group): each place
/// once, in the order the rows name them. Nothing else counts places.
pub fn place_list<'a>(
    rows: impl IntoIterator<Item = &'a RowPlaces>,
    which: Listed,
) -> Vec<SitePlace> {
    distinct_places(
        rows.into_iter()
            .filter(|r| match which {
                Listed::Found => matches!(
                    r.standing,
                    Standing::Accepted | Standing::Question | Standing::ToDo
                ),
                Listed::ToDo => r.standing == Standing::ToDo,
            })
            .flat_map(|r| r.at.iter().cloned()),
    )
}

/// `places`, each once, in the order they come: one list of several ([`place_list`]).
pub fn distinct_places(places: impl IntoIterator<Item = SitePlace>) -> Vec<SitePlace> {
    let mut seen = std::collections::HashSet::new();
    places
        .into_iter()
        .filter(|at| seen.insert(at.clone()))
        .collect()
}

// ── The one place rule for counting (single counts, work order A) ─────────────────────────

/// What a row must tell the place rule: where it is, how bad, and which bucket it is in. The
/// workbook's rows and the PDF's matrix refs both implement it, so one function groups both.
pub trait PlaceRow {
    fn place_repo(&self) -> &str;
    fn place_path(&self) -> &str;
    fn place_line(&self) -> usize;
    /// The rule of the row. It is part of the place key only for a whole-file problem (line 0).
    fn place_rule_id(&self) -> &str;
    /// The package of a dependency advisory row, else empty. It is part of the place key for a
    /// whole-file problem ([`place_key`]).
    fn place_subject(&self) -> &str {
        ""
    }
    fn place_severity(&self) -> &str;
    /// `"do_now"` | `"do_next"` | `"plan"` | `"accepted"` | `"informational"` | `"held"`.
    fn place_bucket(&self) -> &str;
}

/// The fix order a place is recommended in: the earliest of its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FixOrder {
    First,
    Next,
    Later,
}

/// THE one class of a place and of a Fix (#285: once two near-twin types). The derived order is
/// the print and plan order of Fixes: First, Next, Later, then the classes with nothing to act
/// on. A place does not sort by it: a place's class comes from its rows by the fail closed
/// precedence of [`class_of_place`], where a held row wins over a row to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FixClass {
    /// For action, in this order: a place with a row to act on and no held row; a Fix with at
    /// least one such place, at the earliest order among them.
    Order(FixOrder),
    /// A place with any held row; a Fix with no place for action and at least one such place.
    NeedsDecision,
    /// Nothing to act on and nothing held, and at least one row (or place) information only.
    InformationOnly,
    /// Every row (or place) accepted as a risk.
    AcceptedRisk,
}

impl FixClass {
    /// Whether the class is an order: the place or Fix is for action.
    pub fn is_for_action(self) -> bool {
        matches!(self, Self::Order(_))
    }
}

impl Default for FixClass {
    /// Fail closed: a class nobody worked out is never settled, so it needs a decision.
    fn default() -> Self {
        Self::NeedsDecision
    }
}

/// One place: the row that heads it, every row at it (the head first) and its class.
#[derive(Debug)]
pub struct Place<'a, T> {
    pub head: &'a T,
    pub members: Vec<&'a T>,
    pub class: FixClass,
}

fn severity_order(sev: &str) -> u8 {
    camerata_rules::severity_bounds::severity_rank(sev)
}

/// The class of one row's bucket. An unknown bucket needs a decision: a row the rule does not
/// know is never counted as settled.
fn class_of_bucket(bucket: &str) -> FixClass {
    match bucket {
        "do_now" => FixClass::Order(FixOrder::First),
        "do_next" => FixClass::Order(FixOrder::Next),
        "plan" => FixClass::Order(FixOrder::Later),
        "informational" => FixClass::InformationOnly,
        "accepted" => FixClass::AcceptedRisk,
        _ => FixClass::NeedsDecision,
    }
}

/// The FAIL CLOSED precedence of a place's rows, lowest first: a place with any held row needs a
/// decision whatever else is there, then a place with any row to act on is for action (the
/// earliest order first), then information only, and a place whose every row is accepted is
/// accepted risk.
fn place_precedence(c: FixClass) -> (u8, u8) {
    match c {
        FixClass::NeedsDecision => (0, 0),
        FixClass::Order(FixOrder::First) => (1, 0),
        FixClass::Order(FixOrder::Next) => (1, 1),
        FixClass::Order(FixOrder::Later) => (1, 2),
        FixClass::InformationOnly => (2, 0),
        FixClass::AcceptedRisk => (3, 0),
    }
}

/// The class of a place from the buckets of all its rows (fail closed, see [`place_precedence`]).
pub fn class_of_place<'b>(buckets: impl IntoIterator<Item = &'b str>) -> FixClass {
    buckets
        .into_iter()
        .map(class_of_bucket)
        .min_by_key(|c| place_precedence(*c))
        .unwrap_or(FixClass::NeedsDecision)
}

/// THE Fix order rule, and the only place an order is derived from places: a Fix's order is the
/// earliest order among its places that are for action ([`class_of_place`] gives each place's
/// class). A Fix with no place for action has the class of its places instead (needs a decision,
/// then information only, then accepted risk) and never an order. Every surface (the PDF, the
/// workbook, the tickets, the counts) takes a Fix's order from here. A place's class is the class
/// a Fix of that one place has.
pub fn class_of_fix(place_classes: impl IntoIterator<Item = FixClass>) -> FixClass {
    place_classes
        .into_iter()
        .min()
        // A Fix with no place at all is one nobody has settled: it needs a decision.
        .unwrap_or(FixClass::NeedsDecision)
}

/// The key of a place, as [`place_key`] gives it.
pub type PlaceKey<'a> = (&'a str, &'a str, usize, std::borrow::Cow<'a, str>);

/// The key of a place: (repo, path, line), and for a whole-file problem (line 0) the rule id as
/// well, so the whole-file problems of different rules in one file are separate places. A
/// whole-file row and a line row never share a place. A dependency advisory row also has the
/// `subject` (its package, [`place_subject`]) after the rule id, so a lockfile is one place for
/// each package and not one place for all of them (#610); every other row has no subject and its
/// key is unchanged.
pub fn place_key<'a>(
    repo: &'a str,
    path: &'a str,
    line: usize,
    rule_id: &'a str,
    subject: &str,
) -> PlaceKey<'a> {
    use std::borrow::Cow;
    let rule = match (line, subject.is_empty()) {
        (0, true) => Cow::Borrowed(rule_id),
        (0, false) => Cow::Owned(format!("{rule_id}\n{subject}")),
        _ => Cow::Borrowed(""),
    };
    (repo, path, line, rule)
}

/// THE producer-side grouping of rows into places (#285): one group for each key `key_of` gives
/// (the [`place_key`] of the row), in the order the places first appear, each with its rows in
/// the order they arrive. No row is dropped and no group is empty. Every producer that needs the
/// places of some rows goes through here; the release gate keeps its own copy on purpose.
pub fn group_by_place<'a, T>(
    rows: impl IntoIterator<Item = T>,
    key_of: impl Fn(&T) -> PlaceKey<'a>,
) -> Vec<(PlaceKey<'a>, Vec<T>)> {
    let mut groups: Vec<(PlaceKey<'a>, Vec<T>)> = Vec::new();
    let mut at: HashMap<PlaceKey<'a>, usize> = HashMap::new();
    for row in rows {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let key = key_of(&row);
        let slot = *at.entry(key.clone()).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[slot].1.push(row);
    }
    groups
}

/// THE place rule: one place for each [`place_key`] of the problem rows given ([`group_by_place`]),
/// in the order the places first appear. The head is picked by a total order that never depends
/// on the order the rows arrive in: the worst severity, then the earliest fix order (a held row
/// ranks first), then the stable key (repo, path, line, rule id). The caller passes problem rows
/// only (it knows what a problem is: a defect or a departure that is not ruled out); this function
/// never drops a row.
pub fn places_of<'a, T: PlaceRow>(rows: impl IntoIterator<Item = &'a T>) -> Vec<Place<'a, T>> {
    let rank = |m: &&'a T| {
        (
            severity_order(m.place_severity()),
            place_precedence(class_of_bucket(m.place_bucket())),
            m.place_repo(),
            m.place_path(),
            m.place_line(),
            m.place_rule_id(),
        )
    };
    group_by_place(rows, |&r: &&'a T| {
        place_key(
            r.place_repo(),
            r.place_path(),
            r.place_line(),
            r.place_rule_id(),
            r.place_subject(),
        )
    })
    .into_iter()
    .map(|(_, mut members)| {
        members.sort_by(|a, b| rank(a).cmp(&rank(b)));
        let head = members[0];
        let class = class_of_place(members.iter().map(|m| m.place_bucket()));
        Place {
            head,
            members,
            class,
        }
    })
    .collect()
}
