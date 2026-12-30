//! The site detail's judgments (review UI spec sections 3, 8 and 11; design section 5).
//!
//! The detail pane is the right pane for a focused site in every lane. It edits a field, adds a
//! finding, merges a row into another, splits it to a sub-group, records the client's
//! acknowledgement and deals with what a rerun left stale. Every judgment it makes is a pure
//! function here, with a unit test (spec rule 2); the view in `camerata-ui` chooses words and
//! pixels and the controller performs the I/O.
//!
//! - fields: which fields are editable, their label and chord letter, the control each one
//!   takes, the value a row holds now, and the lines an edited or stale field draws;
//! - requests: the [`NewEditReq`], decision, [`AddFindingReq`] and client-ack bodies, each built
//!   only when its required reason (or who) is there;
//! - the open form: [`DetailMode`] and [`reduce`], the state of whichever form is open;
//! - lines: the decision line (stale, new since the group decision, merged), the held line, the
//!   client line and the stage lines;
//! - [`bridge`]: a site as the old [`FindingView`](crate::triage::FindingView), so the code
//!   viewer and the stacked view (built for the flat Queue) open on a site of the tree.

pub mod anchor;
pub mod bridge;
pub mod replaces;

use std::collections::BTreeMap;

use camerata_api_types::decisions::{DecisionState, NewDecisionReq};
use camerata_api_types::edits::{
    AddFindingReq, ClientAckReq, EditField, FindingAdded, NewEditReq, KNOWN_CATEGORIES,
};
use camerata_api_types::review::{DisagreementField, EscalationState, ReviewLevel};
use camerata_api_types::review_view::{
    AppliedBound, DecisionView, EditView, SiteRow, StoppedDecisionView, TreeLevel,
};

use crate::depends_on_check::answer::{answer_write, AnswerAction, AnswerForm, AnswerWrite};
use crate::depends_on_check::{check_write, with_note, CheckAction, CheckDraft, CheckWrite};
use crate::tree::state::{TreeIndex, TreeState};
use crate::tree::{decision_label, kind_tag_of, marker_chips, outlier_phrase, short_date, Chip};
use crate::triage::TriageState;
use crate::triage::UNDO_WINDOW_MS;

// ── The editable fields ───────────────────────────────────────────────────────────────────

/// The fields a site's own detail edits, in the order spec section 3 lists them. The node
/// summary and the two client reasons of a Fix are edited at the node (WO10).
pub const SITE_FIELDS: [EditField; 10] = [
    EditField::Headline,
    EditField::Detail,
    EditField::Fix,
    EditField::FixType,
    EditField::Severity,
    EditField::RuleId,
    EditField::Kind,
    EditField::Category,
    EditField::Subgroup,
    EditField::Business,
];

/// The severities a reviewer can set (spec section 3). The server also takes `info`, which only
/// an informational row carries, so a row that has it keeps it in its own select.
pub const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

/// The two fix labels the exports print.
pub const FIX_TYPES: [&str; 2] = ["Tailored fix", "Standard fix"];

/// The field's name on the screen.
pub fn field_label(field: EditField) -> &'static str {
    match field {
        EditField::Headline => "Headline",
        EditField::Detail => "Detail",
        EditField::Fix => "Fix",
        EditField::FixType => "Fix type",
        EditField::Severity => "Severity",
        EditField::RuleId => "Rule",
        EditField::Kind => "Kind",
        EditField::Category => "Category",
        EditField::Subgroup => "Rule group",
        EditField::Summary => "Summary",
        EditField::WhyBusiness => "Why it matters to the business",
        EditField::WhyTechnical => "Why it matters technically",
        EditField::Business => "Why it matters to the business (this place)",
    }
}

/// The letter that picks the field after `E` (spec section 8: `H`, `D`, `X` fix, `S` severity,
/// `R` rule, `K` kind, `G` category, `U` sub-group). The spec gives the fix type no letter; `T`
/// is free after `E` (it is Tech debt only on a bare site), so the fix type is `E` then `T`.
/// A summary is edited at its node, so it has none here.
pub fn chord_letter(field: EditField) -> Option<char> {
    match field {
        EditField::Headline => Some('H'),
        EditField::Detail => Some('D'),
        EditField::Fix => Some('X'),
        EditField::FixType => Some('T'),
        EditField::Severity => Some('S'),
        EditField::RuleId => Some('R'),
        EditField::Kind => Some('K'),
        EditField::Category => Some('G'),
        EditField::Subgroup => Some('U'),
        EditField::Business => Some('B'),
        EditField::Summary | EditField::WhyBusiness | EditField::WhyTechnical => None,
    }
}

/// The field a key picks after `E`, in either case.
pub fn field_for_chord(key: &str) -> Option<EditField> {
    let mut chars = key.chars();
    let c = chars.next()?.to_ascii_uppercase();
    if chars.next().is_some() {
        return None;
    }
    SITE_FIELDS
        .into_iter()
        .find(|f| chord_letter(*f) == Some(c))
}

/// The line shown while the pane waits for the field's letter.
pub fn chord_hint() -> String {
    let letters = SITE_FIELDS
        .iter()
        .filter_map(|f| chord_letter(*f).map(|c| format!("{c} {}", field_label(*f).to_lowercase())))
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
    format!("Edit which field? {letters} \u{b7} Esc cancels")
}

/// One choice of a select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlOption {
    pub value: String,
    pub label: String,
}

impl ControlOption {
    fn same(value: &str) -> Self {
        Self {
            value: value.to_string(),
            label: value.to_string(),
        }
    }
}

/// The edit control a field takes (spec section 3, "Control").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// Single-line text.
    Line,
    /// Multi-line text.
    Multi,
    /// A closed list.
    Select(Vec<ControlOption>),
    /// A list of suggestions and free text (the rule id: corpus ids plus any other).
    Combo(Vec<ControlOption>),
    /// The sub-group is changed by a split: a select of the rule's sub-groups plus a new one.
    Split,
    /// The summary of a node, edited at the node head (WO10's `summary_edit_request`).
    NodeSummary,
}

/// What the host knows about the row's surroundings, for the controls and the lines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DetailContext {
    /// The labels of the breadcrumb: category, rule, sub-group.
    pub crumbs: Vec<String>,
    /// The rule ids the run holds, for the rule select (the tree's rule nodes).
    pub rule_ids: Vec<String>,
    /// The labels of the other sub-groups under the row's rule, for a split.
    pub subgroups: Vec<String>,
    /// The state of the group decision a new-since-decision row is new since.
    pub node_decision: Option<DecisionState>,
    /// The sites the host has loaded, for the merge picker: `(site key, path, line, rule id)`.
    pub pool: Vec<PoolSite>,
    /// The merge picker's line when no site in the pool matches: it says what the pool is and
    /// the remedy that works in the lane that drew it.
    pub pool_none: &'static str,
}

/// The tree's merge-picker line for an empty match: its pool is the sub-groups it has opened.
pub const POOL_NONE_TREE: &str = "No loaded site matches. Open its rule group in the tree first.";

/// A site the merge picker can offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSite {
    pub key: String,
    pub path: String,
    pub line: usize,
    pub rule_id: String,
    /// The row is itself merged into another, so it is not a target.
    pub merged: bool,
}

impl PoolSite {
    /// A pool entry for `row`.
    pub fn of(row: &SiteRow) -> Self {
        Self {
            key: row.site_key.clone(),
            path: row.path.clone(),
            line: row.line,
            rule_id: row.rule_id.clone(),
            merged: row.merged_into.is_some(),
        }
    }
}

/// What the lane gives the detail about the row's surroundings, from the tree and the sites it
/// has loaded. `node` is the sub-group the row sits under.
pub fn context_for(
    index: &TreeIndex,
    state: &TreeState,
    node: &str,
    row: &SiteRow,
) -> DetailContext {
    let crumbs = index
        .breadcrumb(node)
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    // Every rule of the run, once, as its id.
    let mut rule_ids: Vec<String> = Vec::new();
    let mut stack: Vec<&str> = index.roots().map(|n| n.id.as_str()).collect();
    while let Some(id) = stack.pop() {
        let Some(n) = index.node(id) else { continue };
        if n.thrown_out {
            continue;
        }
        if n.level == TreeLevel::Rule {
            let rule = n.id.strip_prefix("rule:").unwrap_or(&n.id).to_string();
            if !rule_ids.contains(&rule) {
                rule_ids.push(rule);
            }
        } else if n.level == TreeLevel::Category {
            stack.extend(index.children(id).map(|c| c.id.as_str()));
        }
    }
    rule_ids.sort();
    let subgroups = index
        .parent_of(node)
        .into_iter()
        .flat_map(|parent| index.children(parent))
        .filter(|n| n.level == TreeLevel::Subgroup && n.id != node && !n.thrown_out)
        .map(|n| n.label.clone())
        .collect();
    let node_decision = row
        .new_since_decision
        .as_ref()
        .and_then(|n| index.node(&n.node_id))
        .and_then(|n| n.decision.as_ref())
        .map(|d| d.state.clone());
    let pool = state
        .loaded
        .values()
        .flat_map(|l| l.rows.iter())
        .map(|r| PoolSite::of(r))
        .collect();
    DetailContext {
        crumbs,
        rule_ids,
        subgroups,
        node_decision,
        pool,
        pool_none: POOL_NONE_TREE,
    }
}

/// The control `field` takes on `row`.
pub fn control_for(field: EditField, row: &SiteRow, ctx: &DetailContext) -> Control {
    match field {
        EditField::Headline => Control::Line,
        EditField::Detail | EditField::Fix | EditField::Business => Control::Multi,
        EditField::FixType => {
            Control::Select(FIX_TYPES.iter().map(|f| ControlOption::same(f)).collect())
        }
        EditField::Severity => {
            let mut options: Vec<ControlOption> =
                SEVERITIES.iter().map(|s| ControlOption::same(s)).collect();
            if !SEVERITIES.contains(&row.severity.as_str()) && !row.severity.is_empty() {
                options.insert(0, ControlOption::same(&row.severity));
            }
            Control::Select(options)
        }
        EditField::RuleId => {
            let mut ids: Vec<String> = Vec::new();
            for id in std::iter::once(&row.rule_id).chain(&ctx.rule_ids) {
                if !id.is_empty() && !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
            Control::Combo(ids.iter().map(|i| ControlOption::same(i)).collect())
        }
        EditField::Kind => Control::Select(kind_options(row)),
        EditField::Category => {
            let mut options: Vec<ControlOption> = KNOWN_CATEGORIES
                .iter()
                .map(|c| ControlOption::same(c))
                .collect();
            if let Some(current) = row.category.as_deref().filter(|c| !c.is_empty()) {
                if !KNOWN_CATEGORIES.contains(&current) {
                    options.insert(0, ControlOption::same(current));
                }
            }
            options.insert(
                0,
                ControlOption {
                    value: String::new(),
                    label: "(none)".to_string(),
                },
            );
            Control::Select(options)
        }
        EditField::Subgroup => Control::Split,
        EditField::Summary | EditField::WhyBusiness | EditField::WhyTechnical => {
            Control::NodeSummary
        }
    }
}

/// The kinds the select offers. The server takes a bare tag only for a kind that carries no
/// numbers, so `defect` is the one a reviewer can move a row to; a row that already is a
/// deviation lists it as its current value.
fn kind_options(row: &SiteRow) -> Vec<ControlOption> {
    let current = kind_tag_of(row);
    let mut options = Vec::new();
    if current != "defect" {
        options.push(ControlOption {
            value: current.to_string(),
            label: format!("{current} (current)"),
        });
    }
    options.push(ControlOption::same("defect"));
    options
}

/// The value `field` holds on `row` now.
pub fn current_value(row: &SiteRow, field: EditField, ctx: &DetailContext) -> String {
    match field {
        EditField::Headline => row.headline.clone(),
        EditField::Detail => row.detail.clone(),
        EditField::Fix => row.fix.clone(),
        EditField::FixType => row.fix_type.clone(),
        EditField::Severity => row.severity.clone(),
        EditField::RuleId => row.rule_id.clone(),
        EditField::Kind => kind_tag_of(row).to_string(),
        EditField::Category => row.category.clone().unwrap_or_default(),
        EditField::Subgroup => ctx
            .crumbs
            .get(2)
            .cloned()
            .or_else(|| {
                row.stage2
                    .as_ref()
                    .map(|s| s.subgroup_label.clone())
                    .filter(|l| !l.is_empty())
            })
            .or_else(|| row.group_path.get(2).cloned())
            .unwrap_or_default(),
        EditField::Business => row.why_business.clone(),
        EditField::Summary | EditField::WhyBusiness | EditField::WhyTechnical => String::new(),
    }
}

/// What a field line draws: the value, the edit that is applied to it, and a stale edit beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldState {
    pub field: EditField,
    pub label: &'static str,
    pub value: String,
    /// The latest edit of this field that applies (`mark-edited`).
    pub applied: Option<EditView>,
    /// The latest edit of this field that no longer applies (`mark-stale`).
    pub stale: Option<EditView>,
}

/// The state of `field` on `row`.
pub fn field_state(row: &SiteRow, field: EditField, ctx: &DetailContext) -> FieldState {
    let of_field = || row.edits.iter().filter(move |e| e.field == field);
    FieldState {
        field,
        label: field_label(field),
        value: current_value(row, field, ctx),
        applied: of_field().rfind(|e| !e.stale).cloned(),
        stale: of_field().rfind(|e| e.stale).cloned(),
    }
}

/// The hover on an edited field: the value it replaced, the reason, who and when (spec section 8).
pub fn edit_tip(edit: &EditView) -> String {
    let when = short_date(&edit.at);
    let mut tip = format!("Was: {}", shown(&edit.old));
    if !edit.reason.is_empty() {
        tip.push_str(&format!("\nWhy: {}", edit.reason));
    }
    if !edit.by.is_empty() {
        tip.push_str(&format!("\nBy {}", edit.by));
        if !when.is_empty() {
            tip.push_str(&format!(" on {when}"));
        }
    }
    tip
}

fn shown(value: &str) -> &str {
    if value.is_empty() {
        "(empty)"
    } else {
        value
    }
}

/// The second line under a stale edit's field: the reviewer's text, shown and not applied.
pub fn stale_edit_line(edit: &EditView) -> String {
    format!("Your edit (stale): {}", edit.new)
}

/// The note that says what a stale edit was against, for its tooltip.
pub fn stale_edit_tip(edit: &EditView) -> String {
    format!(
        "You changed \u{201c}{}\u{201d} to \u{201c}{}\u{201d}. The row has changed since, so nothing was applied.",
        edit.old, edit.new
    )
}

// ── The edit request ──────────────────────────────────────────────────────────────────────

/// Why an edit was not posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditRefusal {
    ReasonRequired,
    Unchanged,
    Invalid(String),
}

impl EditRefusal {
    /// The words the form shows.
    pub fn message(&self) -> String {
        match self {
            Self::ReasonRequired => "An edit needs a reason. Say what was wrong.".to_string(),
            Self::Unchanged => "That is the value it already has.".to_string(),
            Self::Invalid(why) => why.clone(),
        }
    }
}

/// What is wrong with `new` as the value of `field`, in words; `None` when it is a value the
/// field can take. Mirrors the server's own validation, which refuses the same values.
pub fn value_problem(field: EditField, new: &str) -> Option<String> {
    let new = new.trim();
    let name = field_label(field);
    match field {
        EditField::Headline
        | EditField::Detail
        | EditField::Fix
        | EditField::RuleId
        | EditField::Summary
        | EditField::WhyBusiness
        | EditField::WhyTechnical
        | EditField::Business => new.is_empty().then(|| format!("{name} cannot be empty.")),
        EditField::Subgroup => new
            .is_empty()
            .then(|| "A rule group needs a name.".to_string()),
        EditField::Severity => {
            let ok = SEVERITIES.contains(&new.to_ascii_lowercase().as_str())
                || new.eq_ignore_ascii_case("info");
            (!ok).then(|| "Severity must be critical, high, medium or low.".to_string())
        }
        EditField::FixType => (!FIX_TYPES.contains(&new))
            .then(|| "The fix type must be Tailored fix or Standard fix.".to_string()),
        EditField::Kind => {
            let ok = new.starts_with('{') || new == "defect";
            (!ok).then(|| {
                "A row can be moved to the kind defect. A deviation needs the convention numbers the engine measured, so it cannot be set by hand."
                    .to_string()
            })
        }
        EditField::Category => None,
    }
}

/// The edit that sets `field` of `row` to `new`, with the reason it needs.
pub fn edit_request(
    row: &SiteRow,
    field: EditField,
    new: &str,
    reason: &str,
    ctx: &DetailContext,
    run_id: &str,
) -> Result<NewEditReq, EditRefusal> {
    let new = new.trim();
    // The value it already has is no change, even when it could not be typed (a deviation).
    let now = current_value(row, field, ctx);
    let same = if field == EditField::Severity {
        new.eq_ignore_ascii_case(now.trim())
    } else {
        new == now.trim()
    };
    if same {
        return Err(EditRefusal::Unchanged);
    }
    if let Some(why) = value_problem(field, new) {
        return Err(EditRefusal::Invalid(why));
    }
    if reason.trim().is_empty() {
        return Err(EditRefusal::ReasonRequired);
    }
    Ok(NewEditReq {
        key: row.site_key.clone(),
        field,
        new: new.to_string(),
        reason: reason.trim().to_string(),
        by: String::new(),
        run_id: run_id.to_string(),
    })
}

/// The undo bar's words after an edit.
pub fn edit_done_message(field: EditField) -> String {
    format!("{} edited.", field_label(field))
}

// ── Split to a sub-group ──────────────────────────────────────────────────────────────────

/// Where a split sends the site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitChoice {
    /// A sub-group of the rule that already exists, by label.
    Existing(String),
    /// A new sub-group, named in the form.
    New,
}

/// The split select's value for "New sub-group". Existing sub-groups are offered by their
/// position in the rule's list, so a label never has to survive as an HTML attribute.
pub const SPLIT_NEW_VALUE: &str = "new";

/// The select value that stands for `choice` among `subgroups`.
pub fn split_option_value(subgroups: &[String], choice: &SplitChoice) -> String {
    match choice {
        SplitChoice::Existing(label) => subgroups
            .iter()
            .position(|s| s == label)
            .map_or_else(|| SPLIT_NEW_VALUE.to_string(), |i| i.to_string()),
        SplitChoice::New => SPLIT_NEW_VALUE.to_string(),
    }
}

/// The choice a select value stands for, or `None` for a value the form never offered.
pub fn split_choice_from_value(subgroups: &[String], value: &str) -> Option<SplitChoice> {
    if value == SPLIT_NEW_VALUE {
        return Some(SplitChoice::New);
    }
    let i: usize = value.parse().ok()?;
    subgroups.get(i).map(|l| SplitChoice::Existing(l.clone()))
}

/// The sub-group name a split posts, or why it cannot.
pub fn split_label(choice: &SplitChoice, new_label: &str) -> Result<String, String> {
    match choice {
        SplitChoice::Existing(label) => Ok(label.clone()),
        SplitChoice::New => {
            let label = new_label.trim();
            if label.is_empty() {
                Err("A new rule group needs a label.".to_string())
            } else {
                Ok(label.to_string())
            }
        }
    }
}

/// The undo bar's words after a split, naming where the site went.
pub fn split_done_message(label: &str) -> String {
    format!("Moved 1 site to \u{201c}{label}\u{201d}. Both rule groups have a new member count.")
}

// ── Merge into another site ───────────────────────────────────────────────────────────────

/// One site the merge picker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeCandidate {
    pub key: String,
    /// `path:line`.
    pub label: String,
    pub rule_id: String,
    /// "Possible duplicate" for the row the engine linked.
    pub note: Option<String>,
}

/// How many sites the picker lists at most.
pub const MERGE_LIST_MAX: usize = 12;

/// Every site `row` can be merged into that matches `query`, in the order the picker lists
/// them: the possible-duplicate link first, then the loaded sites whose `path:line` or rule id
/// contains `query` (every loaded site, nearest first, when the query is empty). Never the row
/// itself, and never a row that is itself merged away.
fn merge_matches(row: &SiteRow, ctx: &DetailContext, query: &str) -> Vec<MergeCandidate> {
    let mut out: Vec<MergeCandidate> = Vec::new();
    if let Some(dup) = row.possible_duplicate_of.as_ref() {
        if dup.key != row.site_key {
            let known = ctx.pool.iter().find(|p| p.key == dup.key);
            if !known.is_some_and(|p| p.merged) {
                out.push(MergeCandidate {
                    key: dup.key.clone(),
                    label: format!("{}:{}", dup.path, dup.line),
                    rule_id: dup.rule_id.clone(),
                    note: Some("Possible duplicate".to_string()),
                });
            }
        }
    }
    // The other causes at this place: one row each, listed after the engine's own link.
    for other in &row.same_place_as {
        if other.key == row.site_key || out.iter().any(|c| c.key == other.key) {
            continue;
        }
        if ctx
            .pool
            .iter()
            .find(|p| p.key == other.key)
            .is_some_and(|p| p.merged)
        {
            continue;
        }
        out.push(MergeCandidate {
            key: other.key.clone(),
            label: format!("{}:{}", row.path, other.line),
            rule_id: other.rule_id.clone(),
            note: Some("same place".to_string()),
        });
    }
    let query = query.trim().to_lowercase();
    for site in &ctx.pool {
        if site.key == row.site_key || site.merged || out.iter().any(|c| c.key == site.key) {
            continue;
        }
        let label = format!("{}:{}", site.path, site.line);
        let matches = query.is_empty()
            || label.to_lowercase().contains(&query)
            || site.rule_id.to_lowercase().contains(&query);
        if matches {
            out.push(MergeCandidate {
                key: site.key.clone(),
                label,
                rule_id: site.rule_id.clone(),
                note: None,
            });
        }
    }
    out
}

/// The sites the picker lists: the first [`MERGE_LIST_MAX`] of the matches.
pub fn merge_candidates(row: &SiteRow, ctx: &DetailContext, query: &str) -> Vec<MergeCandidate> {
    let mut out = merge_matches(row, ctx, query);
    out.truncate(MERGE_LIST_MAX);
    out
}

/// How many sites match the picker's search in all (the list shows at most
/// [`MERGE_LIST_MAX`] of them).
pub fn merge_candidate_total(row: &SiteRow, ctx: &DetailContext, query: &str) -> usize {
    merge_matches(row, ctx, query).len()
}

/// The picker's words when its list is cut short, or `None` when it shows every match.
pub fn merge_shown_line(shown: usize, total: usize) -> Option<String> {
    (total > shown).then(|| format!("{shown} of {total} shown, narrow the search"))
}

/// Why a merge was not posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeRefusal {
    NoTarget,
    ReasonRequired,
    Itself,
}

impl MergeRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoTarget => "Pick the site to merge into.",
            Self::ReasonRequired => "A merge needs a reason. Say why these are one problem.",
            Self::Itself => "A site cannot be merged into itself.",
        }
    }
}

/// The decision that merges `row` into `target`: a site-scope `MergedInto` with a required
/// reason. The row stays in the tree with a pointer; it never disappears.
pub fn merge_request(
    row: &SiteRow,
    target: Option<&str>,
    reason: &str,
    run_id: &str,
) -> Result<NewDecisionReq, MergeRefusal> {
    let target = target
        .filter(|t| !t.is_empty())
        .ok_or(MergeRefusal::NoTarget)?;
    if target == row.site_key {
        return Err(MergeRefusal::Itself);
    }
    if reason.trim().is_empty() {
        return Err(MergeRefusal::ReasonRequired);
    }
    Ok(decision_request(
        row,
        DecisionState::MergedInto(target.to_string()),
        reason,
        run_id,
    ))
}

/// The undo bar's words after a merge.
pub fn merge_done_message(label: &str) -> String {
    format!("Merged into {label}. The row stays in the tree.")
}

/// The decision over what the reviewer saw on the row: the server refuses it when another decision
/// is in force by now, or another stale one waits there, so a row that is out of date never takes
/// the place of a newer decision (#798, #1713).
fn decision_request(
    row: &SiteRow,
    state: DecisionState,
    reason: &str,
    run_id: &str,
) -> NewDecisionReq {
    crate::tree::batch::site_decision_request(
        &crate::tree::batch::seen_member(row),
        state,
        reason,
        run_id,
    )
}

// ── A row the engine threw out ───────────────────────────────────────────────────────────

/// What the detail says when a ruling is refused on a thrown-out row: the server's own rule, in
/// words, before any request is made.
pub const THROWN_OUT_REFUSAL: &str = "The engine threw this row out, so it is in no package. Put it back into review to rule on it, or confirm it was rightly thrown out.";

/// Whether `row` is thrown out and not put back (it carries its throw-out reason until it is
/// restored). Such a row takes only two decisions, which the server enforces: put it back, or
/// confirm the throw-out (a false positive).
pub fn is_thrown_out(row: &SiteRow) -> bool {
    row.thrown_out_reason.is_some()
}

/// Whether a ruling of `state` is refused on `row` (the server answers 409): every ruling but a
/// false positive on a thrown-out row.
pub fn ruling_refused(row: &SiteRow, state: TriageState) -> bool {
    is_thrown_out(row) && state != TriageState::FalsePositive
}

/// The request for a site ruling from the keyboard or a button, or the words that say why it is
/// not made. A ruling the server would refuse is refused here, so nothing is posted.
pub fn ruling_request(
    row: &SiteRow,
    state: TriageState,
    reason: &str,
    run_id: &str,
) -> Result<NewDecisionReq, String> {
    if ruling_refused(row, state) {
        return Err(THROWN_OUT_REFUSAL.to_string());
    }
    let decision = crate::tree::batch::decision_state_for(state)
        .ok_or_else(|| "That is not a ruling.".to_string())?;
    Ok(decision_request(row, decision, reason, run_id))
}

/// The two things a thrown-out row can be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrowOutChoice {
    /// Put it back into review: it is then held until decided.
    PutBack,
    /// Confirm the engine was right to throw it out: it stays out of every package.
    Confirm,
}

impl ThrowOutChoice {
    /// The button and the form's commit word.
    pub fn label(self) -> &'static str {
        match self {
            Self::PutBack => "Put it back into review",
            Self::Confirm => "Confirm thrown out",
        }
    }
}

/// The put-back or confirm form: a required reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThrowOutDraft {
    pub choice: ThrowOutChoice,
    pub reason: String,
    pub error: Option<String>,
}

// ── Add a finding ─────────────────────────────────────────────────────────────────────────

/// One field of the add form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddField {
    Repo,
    Path,
    Line,
    RuleId,
    Kind,
    Severity,
    Headline,
    Detail,
    Fix,
    Reason,
}

/// Where the snippet of the add form stands. It is read from the source at the line and shown
/// read-only.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Snippet {
    #[default]
    NotLoaded,
    Loading,
    /// The text of the line.
    Loaded(String),
    /// The source could not give the line, with the reason.
    Failed(String),
}

/// The add form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddDraft {
    pub repo: String,
    pub path: String,
    pub line: String,
    pub rule_id: String,
    pub kind: String,
    pub severity: String,
    pub headline: String,
    pub detail: String,
    pub fix: String,
    pub reason: String,
    pub snippet: Snippet,
    pub error: Option<String>,
}

impl AddDraft {
    /// A form prefilled from the focused site (or from the line the code viewer is on).
    pub fn at(repo: &str, path: &str, line: usize, rule_id: &str) -> Self {
        Self {
            repo: repo.to_string(),
            path: path.to_string(),
            line: if line == 0 {
                String::new()
            } else {
                line.to_string()
            },
            rule_id: rule_id.to_string(),
            kind: "defect".to_string(),
            severity: "medium".to_string(),
            headline: String::new(),
            detail: String::new(),
            fix: String::new(),
            reason: String::new(),
            snippet: Snippet::NotLoaded,
            error: None,
        }
    }

    /// A form prefilled from `row`: its repo, file and line, and its rule.
    pub fn from_row(row: &SiteRow) -> Self {
        Self::at(&row.repo, &row.path, row.line, &row.rule_id)
    }

    /// The line number, when the text in the field is one.
    pub fn line_number(&self) -> Option<usize> {
        self.line.trim().parse::<usize>().ok().filter(|n| *n > 0)
    }

    fn set(&mut self, field: AddField, text: String) {
        let slot = match field {
            AddField::Repo => &mut self.repo,
            AddField::Path => &mut self.path,
            AddField::Line => &mut self.line,
            AddField::RuleId => &mut self.rule_id,
            AddField::Kind => &mut self.kind,
            AddField::Severity => &mut self.severity,
            AddField::Headline => &mut self.headline,
            AddField::Detail => &mut self.detail,
            AddField::Fix => &mut self.fix,
            AddField::Reason => &mut self.reason,
        };
        *slot = text;
        // Where the finding is has changed, so the snippet shown is for another line.
        if matches!(field, AddField::Repo | AddField::Path | AddField::Line) {
            self.snippet = Snippet::NotLoaded;
        }
    }
}

/// The request that adds a finding, or what is missing from the form, in words. The server runs
/// the evidence check; this only refuses what the server would refuse as incomplete.
pub fn add_request(draft: &AddDraft) -> Result<AddFindingReq, String> {
    let missing = |what: &str| Err(format!("A finding needs {what}."));
    if draft.repo.trim().is_empty() || draft.path.trim().is_empty() {
        return missing("a repo and a file path");
    }
    let Some(line) = draft.line_number() else {
        return missing("a line number");
    };
    if draft.rule_id.trim().is_empty() {
        return missing("a rule id");
    }
    if draft.headline.trim().is_empty() || draft.detail.trim().is_empty() {
        return missing("a headline and an explanation");
    }
    let snippet = match &draft.snippet {
        Snippet::Loaded(text) if !text.trim().is_empty() => text.clone(),
        Snippet::Loading => return Err("The code at that line is still loading.".to_string()),
        Snippet::Failed(why) => return Err(why.clone()),
        _ => return Err("Load the code at that line first: the finding quotes it.".to_string()),
    };
    if draft.reason.trim().is_empty() {
        return Err(
            "A finding the engine missed needs a reason. Say why you added it.".to_string(),
        );
    }
    let kind = serde_json::from_value(serde_json::json!({ "kind": draft.kind.trim() }))
        .map_err(|_| "Pick what the row is: defect.".to_string())?;
    Ok(AddFindingReq {
        repo: draft.repo.trim().to_string(),
        path: draft.path.trim().to_string(),
        line,
        rule_id: draft.rule_id.trim().to_string(),
        severity: draft.severity.trim().to_ascii_lowercase(),
        snippet,
        headline: draft.headline.trim().to_string(),
        detail: draft.detail.trim().to_string(),
        fix: draft.fix.trim().to_string(),
        kind: Some(kind),
        category: None,
        reason: draft.reason.trim().to_string(),
        by: String::new(),
    })
}

/// What the evidence check said about an added finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddedOutcome {
    /// The check found the snippet near the line.
    Verified,
    /// The check did not find it: the row is in, and held from every export until it is decided.
    /// Carries the gate's reason.
    Held(String),
}

/// The check's answer to an added finding.
pub fn added_outcome(done: &FindingAdded) -> AddedOutcome {
    if done.evidence_verified {
        AddedOutcome::Verified
    } else {
        AddedOutcome::Held(refusal_text(&done.evidence_note))
    }
}

/// The gate's reason in a sentence a reviewer can act on.
pub fn refusal_text(note: &str) -> String {
    let note = note.trim();
    if note.is_empty() {
        "The evidence check did not find the quoted code at that line.".to_string()
    } else {
        note.to_string()
    }
}

/// What the pane says after an added finding: where it is and, when the check held it, why.
pub fn added_message(outcome: &AddedOutcome) -> String {
    match outcome {
        AddedOutcome::Verified => {
            "Finding added. It is in its node with your edit mark.".to_string()
        }
        AddedOutcome::Held(why) => format!(
            "Finding added, but the evidence check held it: {why} It stays out of every export until you decide it."
        ),
    }
}

/// The lines of the snippet the form shows read-only, from the source's window.
pub fn snippet_at_line(start_line: usize, lines: &[String], line: usize) -> Option<String> {
    let at = line.checked_sub(start_line)?;
    lines.get(at).cloned().filter(|l| !l.trim().is_empty())
}

// ── Client acknowledgement ────────────────────────────────────────────────────────────────

/// Where a row stands with the client's acknowledgement (spec section 8, "Client").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AckState {
    /// Only Ignored rows have a client line.
    NotApplicable,
    /// Ignored, and the client has not confirmed: "Needs client confirmation".
    Needed { decision_id: String },
    /// The client accepted the risk.
    Acknowledged {
        by: String,
        at: String,
        note: String,
    },
}

/// The client line of `row`.
pub fn ack_state(row: &SiteRow) -> AckState {
    match &row.decision {
        Some(d) if d.state == DecisionState::Ignored => match &d.confirmed_by_client {
            Some(ack) => AckState::Acknowledged {
                by: ack.by.clone(),
                at: ack.at.clone(),
                note: ack.note.clone(),
            },
            None => AckState::Needed {
                decision_id: d.id.clone(),
            },
        },
        _ => AckState::NotApplicable,
    }
}

/// The client line in words: `Accepted risk: <reason>` once acknowledged (exactly as the
/// exports print it), else `Needs client confirmation`.
pub fn ack_line(row: &SiteRow) -> Option<String> {
    match ack_state(row) {
        AckState::NotApplicable => None,
        AckState::Needed { .. } => Some("Needs client confirmation".to_string()),
        AckState::Acknowledged { .. } => {
            let reason = row
                .decision
                .as_ref()
                .map(|d| d.reason.trim().to_string())
                .unwrap_or_default();
            Some(if reason.is_empty() {
                "Accepted risk".to_string()
            } else {
                format!("Accepted risk: {reason}")
            })
        }
    }
}

/// Who acknowledged it and when, for the line under an acknowledged row.
pub fn ack_detail(row: &SiteRow) -> Option<String> {
    let AckState::Acknowledged { by, at, note } = ack_state(row) else {
        return None;
    };
    let when = short_date(&at);
    let mut text = format!("Confirmed by {by}");
    if !when.is_empty() {
        text.push_str(&format!(" on {when}"));
    }
    if !note.trim().is_empty() {
        text.push_str(&format!(": {}", note.trim()));
    }
    Some(text)
}

/// The decision id the acknowledgement is recorded on, only for a row that can have one.
pub fn ack_target(row: &SiteRow) -> Option<String> {
    match ack_state(row) {
        AckState::Needed { decision_id } => Some(decision_id),
        _ => None,
    }
}

/// Why an acknowledgement was not posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckRefusal {
    NotIgnored,
    WhoRequired,
}

impl AckRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotIgnored => "Only an Ignored row can be acknowledged by the client.",
            Self::WhoRequired => "Say who at the client acknowledged it.",
        }
    }
}

/// The acknowledgement of `row`: `(decision id, request)`. Refused for a row that is not
/// Ignored (or already acknowledged) and when nobody is named.
pub fn client_ack_request(
    row: &SiteRow,
    by: &str,
    note: &str,
) -> Result<(String, ClientAckReq), AckRefusal> {
    let id = ack_target(row).ok_or(AckRefusal::NotIgnored)?;
    if by.trim().is_empty() {
        return Err(AckRefusal::WhoRequired);
    }
    Ok((
        id,
        ClientAckReq {
            by: by.trim().to_string(),
            note: note.trim().to_string(),
        },
    ))
}

// ── Stale, moved and new since decision ───────────────────────────────────────────────────

/// A button on the decision line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineAction {
    Reapply,
    Discard,
}

impl LineAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Reapply => "Reapply",
            Self::Discard => "Discard",
        }
    }
}

/// How the decision line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineTone {
    /// A decision stands.
    Decided,
    /// Nobody has decided it.
    Unresolved,
    /// Unresolved beside a decision that no longer applies, or a member the group decision did
    /// not cover.
    Warning,
}

/// The Decision line of the detail (spec section 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionLine {
    pub text: String,
    pub tone: LineTone,
    /// The decision came from a node and not from the reviewer looking at this site.
    pub inherited: bool,
    /// What the line offers: Reapply and Discard beside a stale decision, else nothing.
    pub actions: Vec<LineAction>,
}

/// The decision line of `row`.
pub fn decision_line(row: &SiteRow, ctx: &DetailContext) -> DecisionLine {
    if let Some(d) = &row.decision {
        let text = match (&d.state, &row.merged_into) {
            (DecisionState::MergedInto(_), Some(m)) => format!("Merged into {}", m.label),
            (state, _) => decision_label(state).to_string(),
        };
        let reason = d.reason.trim();
        return DecisionLine {
            text: if reason.is_empty() || matches!(d.state, DecisionState::MergedInto(_)) {
                text
            } else {
                format!("{text} \u{b7} \u{201c}{reason}\u{201d}")
            },
            tone: LineTone::Decided,
            inherited: d.inherited_from.is_some(),
            actions: Vec::new(),
        };
    }
    if let Some(stopped) = &row.stopped_decision {
        return DecisionLine {
            text: stopped_decision_text(stopped),
            tone: LineTone::Warning,
            inherited: false,
            actions: Vec::new(),
        };
    }
    if let Some(stale) = &row.stale_decision {
        let answer_goes = row.stale_check.as_ref().is_some_and(|c| c.answer_goes);
        let check = if answer_goes {
            ANSWER_WAS_TAKEN_BACK
        } else {
            ""
        };
        return DecisionLine {
            text: format!(
                "{}{check}{}{}",
                stale_decision_text(stale),
                moved_since_text(row),
                calls_since_text(row)
            ),
            tone: LineTone::Warning,
            inherited: false,
            // Reapply posts the old ruling again; on a thrown-out row the server takes only a
            // false positive, so anything else could only be refused.
            actions: if is_thrown_out(row) && stale.state != DecisionState::FalsePositive {
                vec![LineAction::Discard]
            } else {
                vec![LineAction::Reapply, LineAction::Discard]
            },
        };
    }
    if let Some(n) = &row.new_since_decision {
        let verb = match &ctx.node_decision {
            Some(state) => verb_for(state),
            None => "decided",
        };
        let date = short_date(&n.decided_at);
        let on = if date.is_empty() {
            String::new()
        } else {
            format!(" on {date}")
        };
        return DecisionLine {
            text: format!(
                "Unresolved \u{b7} new since you {verb} this group{on} ({} {})",
                n.covered,
                if n.covered == 1 { "other" } else { "others" }
            ),
            tone: LineTone::Warning,
            inherited: false,
            actions: Vec::new(),
        };
    }
    DecisionLine {
        text: "Unresolved".to_string(),
        tone: LineTone::Unresolved,
        inherited: false,
        actions: Vec::new(),
    }
}

fn verb_for(state: &DecisionState) -> &'static str {
    match state {
        DecisionState::Confirmed => "confirmed",
        DecisionState::Ignored => "ignored",
        DecisionState::FalsePositive => "marked false positive",
        DecisionState::TechDebtNow | DecisionState::TechDebtLater => "saved as tech debt",
        DecisionState::MergedInto(_) | DecisionState::EngineRestored => "decided",
    }
}

/// `Unresolved · needs a decision again: its severity went up after the group was decided. It was
/// Confirmed on 11-04, "policy exists upstream".`
pub fn stopped_decision_text(stopped: &StoppedDecisionView) -> String {
    format!(
        "Unresolved \u{b7} {}: {}. It was {}.",
        crate::tree::DECIDE_AGAIN,
        stopped.why.phrase(),
        was_text(&stopped.decision)
    )
}

/// `Unresolved · stale: was Confirmed on 11-04, "policy exists upstream"`.
pub fn stale_decision_text(stale: &DecisionView) -> String {
    format!("Unresolved \u{b7} stale: was {}", was_text(stale))
}

/// `Confirmed on 11-04, "policy exists upstream"`.
fn was_text(stale: &DecisionView) -> String {
    let date = short_date(&stale.decided_at);
    let on = if date.is_empty() {
        String::new()
    } else {
        format!(" on {date}")
    };
    let reason = stale.reason.trim();
    let because = if reason.is_empty() {
        String::new()
    } else {
        format!(", \u{201c}{reason}\u{201d}")
    };
    format!("{}{on}{because}", decision_label(&stale.state))
}

/// Why the group's decision does not count for a row whose code is not as it was. Empty for a row
/// that stands for all calls of a kind, which says what changed itself, and for a decision made on
/// the row.
fn moved_since_text(row: &SiteRow) -> &'static str {
    let calls = row.moved_from.as_ref().is_some_and(|m| m.calls.is_some());
    let of_a_group = |d: &DecisionView| d.inherited_from.is_some();
    match row.stale_decision.as_ref().is_some_and(of_a_group) && !calls {
        true => " \u{b7} its code moved or changed after the group was decided",
        false => "",
    }
}

/// What the stale line says of a check whose answer was being taken back when the code changed.
pub const ANSWER_WAS_TAKEN_BACK: &str =
    " \u{b7} its answer was being taken back, so Reapply brings the check back without it";

/// The most calls that the decision line names.
const MOST_CALLS: usize = 10;

/// What the earlier decision did not cover, for a row that stands for all calls of a kind: ` · 1 call
/// is new: ...`. Empty for any other row.
fn calls_since_text(row: &SiteRow) -> String {
    let Some(calls) = row.moved_from.as_ref().and_then(|m| m.calls.as_ref()) else {
        return String::new();
    };
    let gone = match calls.gone {
        0 => String::new(),
        1 => " 1 call is not there any more.".to_string(),
        n => format!(" {n} calls are not there any more."),
    };
    let new = match calls.new.len() {
        0 => "No call is new.".to_string(),
        n => {
            let first = calls.new.iter().take(MOST_CALLS).map(String::as_str);
            let first = first.collect::<Vec<_>>().join("; ");
            let count = match n {
                1 => "1 call is new".to_string(),
                n => format!("{n} calls are new"),
            };
            let more = match n.saturating_sub(MOST_CALLS) {
                0 => String::new(),
                more => format!("; and {more} more"),
            };
            format!("{count} since then: {first}{more}.")
        }
    };
    format!(" \u{b7} {new}{gone}")
}

/// The decision that reapplies a stale one to `row`: the same state and the same reason,
/// recorded now as a new record. Nothing applies until the reviewer asks.
pub fn reapply_decision_request(row: &SiteRow, run_id: &str) -> Option<NewDecisionReq> {
    let stale = row.stale_decision.as_ref()?;
    // A merge's target is a site key of the old run; it cannot be carried over.
    if matches!(stale.state, DecisionState::MergedInto(_)) {
        return None;
    }
    // A thrown-out row takes only a false positive; any other old ruling would be refused.
    if is_thrown_out(row) && stale.state != DecisionState::FalsePositive {
        return None;
    }
    Some(decision_request(
        row,
        stale.state.clone(),
        &stale.reason,
        run_id,
    ))
}

/// The undo bar's words after a reapplied decision.
pub fn reapply_done_message(row: &SiteRow) -> String {
    let state = row
        .stale_decision
        .as_ref()
        .map_or("decision", |d| decision_label(&d.state));
    format!("{state} reapplied.")
}

/// The red line of a held row (spec section 8, "States").
pub fn held_line(row: &SiteRow) -> Option<String> {
    row.held
        .map(|h| format!("Held from export: {}. Decide it to release.", h.phrase()))
}

// ── The head and the stage lines ──────────────────────────────────────────────────────────

/// The chips of the detail's head: the row's markers with the detail's fuller words (spec
/// section 8: `ESC unauthenticated reach #12`, `outlier: different object`), then a chip for a
/// finding the reviewer added.
pub fn head_chips(row: &SiteRow) -> Vec<Chip> {
    let mut chips: Vec<Chip> = marker_chips(row)
        .into_iter()
        .map(|mut chip| {
            if chip.class.starts_with("mark-esc") {
                let s2 = row.stage2.as_ref();
                if let Some(reason) = s2.and_then(|s| s.reason) {
                    chip.label = format!("{} {}", chip.label, reason.phrase());
                }
                if let Some(rank) = s2.and_then(|s| s.global_rank) {
                    chip.label = format!("{} #{rank}", chip.label);
                }
            } else if chip.class == "mark-outlier" {
                chip.label = format!("outlier: {}", chip.label);
            }
            chip
        })
        .collect();
    chips.extend(crate::tree::place::also_match_chip(row));
    if row.added_by_reviewer && !chips.iter().any(|c| c.class == "mark-edited") {
        chips.push(Chip {
            class: "mark-edited",
            label: "\u{270e} added".to_string(),
            tip: camerata_api_types::triage_words::ADDED.to_string(),
        });
    }
    chips
}

/// How closely the row was reviewed, in words; `None` for a row held for a ruling.
pub fn review_level_text(level: Option<&ReviewLevel>) -> Option<String> {
    // Read by its wire form: the level is worked out in one place on the server and only read
    // here, so this names no variant.
    use camerata_api_types::review::{
        ENGINE_VERIFIED, PERSONALLY_REVIEWED, REVIEWED_AS_PATTERN_PREFIX,
    };
    level.map(|l| {
        let wire = l.as_wire();
        let words = if wire == PERSONALLY_REVIEWED {
            "personally reviewed"
        } else if wire.starts_with(REVIEWED_AS_PATTERN_PREFIX) {
            // The workbook's words for the same level (#614: a Pattern is a cell of Patterns across
            // services only).
            "reviewed with others like it"
        } else if wire == ENGINE_VERIFIED {
            "engine verified"
        } else {
            "reviewed"
        };
        format!("review level: {words}")
    })
}

/// The note written after the severity when stage 2 disagrees with stage 1. Stage 1's value is
/// never overwritten: the disagreement is written beside it (spec section 8).
pub fn severity_note(row: &SiteRow) -> Option<String> {
    let s2 = row.stage2.as_ref()?;
    let d = s2
        .disagreements
        .iter()
        .find(|d| d.field == DisagreementField::Severity)?;
    let why = d.why.trim();
    Some(if why.is_empty() {
        format!("stage 1 said {}; stage 2 disagrees: {}", d.stage1, d.mine)
    } else {
        format!(
            "stage 1 said {}; stage 2 disagrees: {}, \u{201c}{why}\u{201d}",
            d.stage1, d.mine
        )
    })
}

/// What the rule itself says about the row's severity, in plain words, written after the severity
/// on the row detail: which bound changed it and from what, or (a bound that changed nothing) the
/// rule's bounds quietly. `None` for a row with neither. The UI only words what the server
/// carried; it never works a severity out.
pub fn severity_bounds_note(row: &SiteRow) -> Option<String> {
    let b = row.severity_bounds.as_ref()?;
    if !b.applied.is_empty() {
        let said = |bound: &Option<String>, label: &str| match bound {
            Some(v) => format!(" ({label} {v})"),
            None => String::new(),
        };
        let steps: Vec<String> = b
            .applied
            .iter()
            .map(|step| {
                let from = &step.from;
                match step.bound {
                    AppliedBound::Floor => format!(
                        "raised from {from} by the rule's floor{}",
                        said(&b.floor, "at least")
                    ),
                    AppliedBound::Ceiling => format!(
                        "capped from {from} by the rule's ceiling{}",
                        said(&b.ceiling, "at most")
                    ),
                    AppliedBound::DeviationCeiling => match &b.deviation_ceiling {
                        Some(v) => {
                            format!("capped from {from}: a consistency deviation is at most {v}")
                        }
                        None => {
                            format!("capped from {from}: the ceiling for a consistency deviation")
                        }
                    },
                    AppliedBound::NoLocation => {
                        "set to info: the row has no file and line".to_string()
                    }
                }
            })
            .collect();
        return Some(steps.join(", then "));
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(v) = &b.floor {
        parts.push(format!("at least {v}"));
    }
    if let Some(v) = &b.ceiling {
        parts.push(format!("at most {v}"));
    }
    if let Some(v) = &b.deviation_ceiling {
        parts.push(format!("a consistency deviation is at most {v}"));
    }
    (!parts.is_empty()).then(|| format!("rule: {}", parts.join(", ")))
}

/// The Stage 1 line: `high · real yes · effort low · "the key is a literal"`; `None` when stage 1
/// did not read the site.
pub fn stage1_line(row: &SiteRow) -> Option<String> {
    let real = match row.stage1.real.as_str() {
        "" => return None,
        other => other,
    };
    let mut parts = vec![row.stage1.severity.clone(), format!("real {real}")];
    if let Some(effort) = row.stage1.effort.as_deref().filter(|e| !e.is_empty()) {
        parts.push(format!("effort {effort}"));
    }
    if !row.stage1.reason.trim().is_empty() {
        parts.push(format!("\u{201c}{}\u{201d}", row.stage1.reason.trim()));
    }
    Some(parts.join(" \u{b7} "))
}

/// The Stage 2 line: `escalated, unauthenticated reach, rank 12 · why "..." · outlier: different
/// object "..."`; `None` when the group reviewer said nothing about the site.
pub fn stage2_line(row: &SiteRow) -> Option<String> {
    let s2 = row.stage2.as_ref()?;
    let mut parts: Vec<String> = Vec::new();
    let state = match s2.state {
        EscalationState::Escalated => Some("escalated"),
        EscalationState::BelowTheLine => Some("below the line"),
        EscalationState::NotACandidate => None,
    };
    if let Some(state) = state {
        let mut head = state.to_string();
        if let Some(reason) = s2.reason {
            head.push_str(&format!(", {}", reason.phrase()));
        }
        if let Some(rank) = s2.global_rank {
            head.push_str(&format!(", rank {rank}"));
        }
        parts.push(head);
        if !s2.why.trim().is_empty() {
            parts.push(format!("why \u{201c}{}\u{201d}", s2.why.trim()));
        }
    }
    if let Some(reason) = s2.outlier_reason {
        let mut text = format!("outlier: {}", outlier_phrase(reason));
        if !s2.outlier_why.trim().is_empty() {
            text.push_str(&format!(" \u{201c}{}\u{201d}", s2.outlier_why.trim()));
        }
        parts.push(text);
    }
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// The words a reviewer's stage said about the row, for "Use in Detail": the line on the screen
/// without its grades, which mean something in the app only. `None` when it gave no words.
pub fn stage1_note(row: &SiteRow) -> Option<String> {
    let said = row.stage1.reason.trim();
    (!said.is_empty()).then(|| said.to_string())
}

/// [`stage1_note`] of the second reviewer: why it asked for a person, why the row is an outlier and
/// why it rates it differently.
pub fn stage2_note(row: &SiteRow) -> Option<String> {
    let s2 = row.stage2.as_ref()?;
    let mut said: Vec<&str> = Vec::new();
    let differs = s2.disagreements.iter().map(|d| d.why.trim());
    for text in [s2.why.trim(), s2.outlier_why.trim()]
        .into_iter()
        .chain(differs)
    {
        if !text.is_empty() && !said.contains(&text) {
            said.push(text);
        }
    }
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// [`stage1_note`] of the finder: what it could not settle.
pub fn finder_note(row: &SiteRow) -> Option<String> {
    let unsure = camerata_api_types::review::FpReason::FinderUnsure;
    let p = row.possible_false_positive.as_ref()?;
    p.specifics.get(&unsure).cloned()
}

/// The "Also flagged by" line: `eslint/no-secret (web/env.ts:3) · semgrep/hardcoded-key (...)`;
/// `None` when nothing else flagged the site.
pub fn flagged_by_line(row: &SiteRow) -> Option<String> {
    if row.flagged_by.is_empty() {
        return None;
    }
    Some(
        row.flagged_by
            .iter()
            .map(|f| {
                let who = match &f.tool {
                    Some(tool) if !tool.is_empty() => format!("{tool}/{}", f.rule_id),
                    _ => f.rule_id.clone(),
                };
                format!("{who} ({}:{})", f.path, f.line)
            })
            .collect::<Vec<_>>()
            .join(" \u{b7} "),
    )
}

/// The possible-duplicate line: `SEC-KEY-2 at web/env.ts:3`, with the engine's hint.
/// The detail's Possible false positive lines: each reason the engine has to doubt the row, as
/// its short name and its sentence, in the order the row lists them. Empty for a row with none.
pub fn possible_false_positive_lines(row: &SiteRow) -> Vec<(&'static str, String)> {
    row.possible_false_positive
        .iter()
        .flat_map(|p| {
            p.reasons
                .iter()
                .map(move |r| (r.label(), p.sentence_of(*r)))
        })
        .collect()
}

/// One entry of the detail's "Possible duplicate of" line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateEntry {
    /// A key no other entry of the line shares (the site key of the other row, or `engine-link`),
    /// for the list, whatever the labels say.
    pub key: String,
    /// What the line shows: the engine's `SEC-KEY-2 at web/env.ts:3`, or the other cause's title.
    pub label: String,
    /// The hover text.
    pub hint: String,
    /// Where the label opens: the other row (site key, rule id, sub-group). The engine's own link
    /// has no sub-group (empty) and is `None`, plain text, when its target is not in this run.
    pub goto: Option<(String, String, String)>,
}

/// Where a merged row's "Merged into" line jumps to: the target's key, rule id and sub-group
/// (#1137). `None` for a row that is not merged and for a merge whose target the server could not
/// resolve to a rule (plain text, never a link that finds nothing).
pub fn merged_into_jump(row: &SiteRow) -> Option<(String, String, String)> {
    let m = row.merged_into.as_ref()?;
    if m.key.is_empty() || m.rule_id.is_empty() {
        return None;
    }
    Some((m.key.clone(), m.rule_id.clone(), m.group_id.clone()))
}

/// The entries of the "Possible duplicate of" line: the engine's link first, then each other
/// cause with a row at the same place, nearest first, each row once. Empty for a row with none.
pub fn duplicate_entries(row: &SiteRow) -> Vec<DuplicateEntry> {
    let mut out = Vec::new();
    if let Some((label, hint)) = duplicate_line(row) {
        // The engine's link jumps to its row (#1137) when the server resolved the target to a
        // rule. A link with no rule names a row this run no longer has: plain text, never a
        // button that finds nothing. The link carries no sub-group, so the tree reads the rule's
        // node to find the row.
        let goto = row
            .possible_duplicate_of
            .as_ref()
            .filter(|d| !d.rule_id.is_empty() && !d.key.is_empty())
            .map(|d| (d.key.clone(), d.rule_id.clone(), d.group_id.clone()));
        out.push(DuplicateEntry {
            key: "engine-link".to_string(),
            label,
            hint,
            goto,
        });
    }
    let linked = row.possible_duplicate_of.as_ref().map(|d| d.key.as_str());
    for other in &row.same_place_as {
        if Some(other.key.as_str()) == linked {
            continue;
        }
        out.push(DuplicateEntry {
            key: other.key.clone(),
            label: other.title.clone(),
            hint: {
                let place = format!(
                    "{} at line {}, another cause at the same place",
                    other.rule_id, other.line
                );
                if other.reason.trim().is_empty() {
                    place
                } else {
                    format!("{place}. The check says: {}", other.reason.trim())
                }
            },
            goto: Some((
                other.key.clone(),
                other.rule_id.clone(),
                other.group_id.clone(),
            )),
        });
    }
    out
}

pub fn duplicate_line(row: &SiteRow) -> Option<(String, String)> {
    let d = row.possible_duplicate_of.as_ref()?;
    Some((
        format!("{} at {}:{}", d.rule_id, d.path, d.line),
        d.hint.clone(),
    ))
}

// ── The open form ─────────────────────────────────────────────────────────────────────────

/// A field edit that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditDraft {
    pub field: EditField,
    pub value: String,
    pub reason: String,
    pub error: Option<String>,
}

/// The merge picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeDraft {
    pub query: String,
    pub target: Option<String>,
    pub reason: String,
    pub error: Option<String>,
}

/// The split picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDraft {
    pub choice: SplitChoice,
    pub new_label: String,
    pub reason: String,
    pub error: Option<String>,
}

/// The client acknowledgement form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckDraft {
    pub by: String,
    pub note: String,
    pub error: Option<String>,
}

/// What the detail pane is doing besides showing the site.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DetailMode {
    #[default]
    Viewing,
    /// `E` was pressed and the pane waits for the field's letter.
    PickField,
    Edit(EditDraft),
    Merge(MergeDraft),
    Split(SplitDraft),
    Add(Box<AddDraft>),
    Ack(AckDraft),
    ThrowOut(ThrowOutDraft),
    /// "Depends on a check".
    Check(Box<CheckDraft>),
    /// "Record the answer" of an open check.
    Answer(AnswerForm),
}

impl DetailMode {
    /// A form is open (so the tree's keys are off while the reviewer types in it).
    pub fn is_form(&self) -> bool {
        !matches!(self, Self::Viewing | Self::PickField)
    }

    /// The error the open form shows.
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Edit(d) => d.error.as_deref(),
            Self::Merge(d) => d.error.as_deref(),
            Self::Split(d) => d.error.as_deref(),
            Self::Add(d) => d.error.as_deref(),
            Self::Ack(d) => d.error.as_deref(),
            Self::ThrowOut(d) => d.error.as_deref(),
            Self::Check(d) => d.error.as_deref(),
            Self::Answer(d) => d.error.as_deref(),
            Self::Viewing | Self::PickField => None,
        }
    }

    /// Show `message` in the open form.
    pub fn with_error(mut self, message: String) -> Self {
        match &mut self {
            Self::Edit(d) => d.error = Some(message),
            Self::Merge(d) => d.error = Some(message),
            Self::Split(d) => d.error = Some(message),
            Self::Add(d) => d.error = Some(message),
            Self::Ack(d) => d.error = Some(message),
            Self::ThrowOut(d) => d.error = Some(message),
            Self::Check(d) => d.error = Some(message),
            Self::Answer(d) => d.error = Some(message),
            Self::Viewing | Self::PickField => {}
        }
        self
    }
}

/// What the reviewer did in the pane that changes the form (not a write).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailAction {
    /// `E`: wait for the field's letter.
    PickField,
    BeginEdit(EditField),
    BeginMerge,
    BeginSplit,
    /// Open the add form; the line comes from the focused site, or from the code viewer.
    BeginAdd,
    BeginAck,
    /// Put back or confirm a thrown-out row.
    BeginThrowOut(ThrowOutChoice),
    /// "Use in Detail": open the Detail for editing with this stored note below its text.
    UseNote(String),
    /// "Depends on a check": open its form, filled in.
    BeginCheck,
    /// A change in that form.
    Check(CheckAction),
    /// "Record the answer": open its form on a row with an open check.
    BeginAnswer,
    /// A change in that form.
    Answer(AnswerAction),
    /// The main value of the open form: the field's text, the merge search, the new sub-group's
    /// label or who acknowledged.
    Text(String),
    /// The reason (or the acknowledgement's note).
    Reason(String),
    /// A pick in a list: a merge target's key.
    Pick(String),
    Split(SplitChoice),
    Add(AddField, String),
    Cancel,
}

impl DetailAction {
    /// It opens a form in the pane, in the place of the one that is there.
    pub fn opens_a_form(&self) -> bool {
        matches!(
            self,
            Self::BeginAck
                | Self::BeginAdd
                | Self::BeginMerge
                | Self::BeginSplit
                | Self::BeginEdit(_)
                | Self::BeginCheck
                | Self::BeginAnswer
                | Self::UseNote(_)
        )
    }
}

/// The form after `action`. Writing and loading are the controller's; this only changes what is
/// typed and picked. `row` is the focused site.
pub fn reduce(
    mode: DetailMode,
    action: &DetailAction,
    row: &SiteRow,
    ctx: &DetailContext,
) -> DetailMode {
    // The edits route finds only the report's findings, so an edit on a thrown-out row would
    // answer `unknown_site`: no edit or split form opens on one.
    if is_thrown_out(row)
        && matches!(
            action,
            DetailAction::PickField
                | DetailAction::BeginEdit(_)
                | DetailAction::BeginSplit
                | DetailAction::UseNote(_)
        )
    {
        return mode;
    }
    match action {
        DetailAction::PickField => DetailMode::PickField,
        DetailAction::BeginEdit(field) => {
            if *field == EditField::Subgroup {
                return reduce(mode, &DetailAction::BeginSplit, row, ctx);
            }
            if matches!(
                field,
                EditField::Summary | EditField::WhyBusiness | EditField::WhyTechnical
            ) {
                return mode;
            }
            DetailMode::Edit(EditDraft {
                field: *field,
                value: current_value(row, *field, ctx),
                reason: String::new(),
                error: None,
            })
        }
        DetailAction::UseNote(note) => DetailMode::Edit(EditDraft {
            field: EditField::Detail,
            value: with_note(&row.detail, note),
            reason: crate::depends_on_check::NOTE_REASON.to_string(),
            error: None,
        }),
        DetailAction::BeginCheck if crate::depends_on_check::refused(row).is_some() => mode,
        DetailAction::BeginCheck => DetailMode::Check(Box::new(CheckDraft::for_row(row))),
        DetailAction::Check(change) => match mode {
            DetailMode::Check(d) => DetailMode::Check(Box::new(d.apply(change))),
            other => other,
        },
        DetailAction::BeginAnswer => AnswerForm::for_row(row).map_or(mode, DetailMode::Answer),
        DetailAction::Answer(change) => match mode {
            DetailMode::Answer(d) => DetailMode::Answer(d.apply(change)),
            other => other,
        },
        // A merge is a ruling the server refuses on a thrown-out row: the form does not open.
        DetailAction::BeginMerge if is_thrown_out(row) => mode,
        DetailAction::BeginMerge => DetailMode::Merge(MergeDraft {
            query: String::new(),
            target: row
                .possible_duplicate_of
                .as_ref()
                .map(|d| d.key.clone())
                .or_else(|| row.same_place_as.first().map(|o| o.key.clone()))
                .filter(|k| *k != row.site_key),
            reason: String::new(),
            error: None,
        }),
        DetailAction::BeginSplit => DetailMode::Split(SplitDraft {
            choice: ctx
                .subgroups
                .first()
                .map_or(SplitChoice::New, |l| SplitChoice::Existing(l.clone())),
            new_label: String::new(),
            reason: String::new(),
            error: None,
        }),
        DetailAction::BeginAdd => DetailMode::Add(Box::new(AddDraft::from_row(row))),
        DetailAction::BeginAck => match ack_state(row) {
            AckState::Needed { .. } => DetailMode::Ack(AckDraft {
                by: String::new(),
                note: String::new(),
                error: None,
            }),
            _ => mode,
        },
        DetailAction::BeginThrowOut(choice) if is_thrown_out(row) => {
            DetailMode::ThrowOut(ThrowOutDraft {
                choice: *choice,
                reason: String::new(),
                error: None,
            })
        }
        DetailAction::BeginThrowOut(_) => mode,
        DetailAction::Cancel => DetailMode::Viewing,
        DetailAction::Text(text) => match mode {
            DetailMode::Edit(d) => DetailMode::Edit(EditDraft {
                value: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Merge(d) => DetailMode::Merge(MergeDraft {
                query: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Split(d) => DetailMode::Split(SplitDraft {
                new_label: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Ack(d) => DetailMode::Ack(AckDraft {
                by: text.clone(),
                error: None,
                ..d
            }),
            other => other,
        },
        DetailAction::Reason(text) => match mode {
            DetailMode::Edit(d) => DetailMode::Edit(EditDraft {
                reason: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Merge(d) => DetailMode::Merge(MergeDraft {
                reason: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Split(d) => DetailMode::Split(SplitDraft {
                reason: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Ack(d) => DetailMode::Ack(AckDraft {
                note: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::ThrowOut(d) => DetailMode::ThrowOut(ThrowOutDraft {
                reason: text.clone(),
                error: None,
                ..d
            }),
            DetailMode::Add(mut d) => {
                d.set(AddField::Reason, text.clone());
                d.error = None;
                DetailMode::Add(d)
            }
            other => other,
        },
        DetailAction::Pick(key) => match mode {
            DetailMode::Merge(d) => DetailMode::Merge(MergeDraft {
                target: Some(key.clone()),
                error: None,
                ..d
            }),
            other => other,
        },
        DetailAction::Split(choice) => match mode {
            DetailMode::Split(d) => DetailMode::Split(SplitDraft {
                choice: choice.clone(),
                error: None,
                ..d
            }),
            other => other,
        },
        DetailAction::Add(field, text) => match mode {
            DetailMode::Add(mut d) => {
                d.set(*field, text.clone());
                d.error = None;
                DetailMode::Add(d)
            }
            other => other,
        },
    }
}

/// What a commit writes. The controller posts it and, on success, shows `done`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailWrite {
    Edit {
        req: NewEditReq,
        done: String,
    },
    Decision {
        req: NewDecisionReq,
        done: String,
    },
    /// The check of "Depends on a check", its severity and its Confirmed: one step for the
    /// reviewer.
    Check(Box<CheckWrite>),
    /// The answer of a check, with what it makes of the rows.
    Answer(AnswerWrite),
    Add(AddFindingReq),
    Ack {
        decision_id: String,
        req: ClientAckReq,
    },
}

/// The write the open form makes, or the words that say why it cannot yet. Nothing is posted
/// from a form that fails here, so a missing reason never reaches the server.
pub fn commit(
    mode: &DetailMode,
    row: &SiteRow,
    ctx: &DetailContext,
    run_id: &str,
) -> Result<DetailWrite, String> {
    match mode {
        DetailMode::Viewing | DetailMode::PickField => {
            Err("Nothing is open to commit.".to_string())
        }
        DetailMode::Edit(d) => {
            let req = edit_request(row, d.field, &d.value, &d.reason, ctx, run_id)
                .map_err(|e| e.message())?;
            Ok(DetailWrite::Edit {
                done: edit_done_message(d.field),
                req,
            })
        }
        DetailMode::Merge(d) => {
            let req = merge_request(row, d.target.as_deref(), &d.reason, run_id)
                .map_err(|e| e.message().to_string())?;
            let label = ctx
                .pool
                .iter()
                .find(|p| Some(&p.key) == d.target.as_ref())
                .map(|p| format!("{}:{}", p.path, p.line))
                .or_else(|| {
                    row.possible_duplicate_of
                        .as_ref()
                        .filter(|dup| Some(&dup.key) == d.target.as_ref())
                        .map(|dup| format!("{}:{}", dup.path, dup.line))
                })
                .or_else(|| {
                    row.same_place_as
                        .iter()
                        .find(|o| Some(&o.key) == d.target.as_ref())
                        .map(|o| format!("{}:{}", row.path, o.line))
                })
                .unwrap_or_else(|| "the other site".to_string());
            Ok(DetailWrite::Decision {
                done: merge_done_message(&label),
                req,
            })
        }
        DetailMode::Split(d) => {
            let label = split_label(&d.choice, &d.new_label)?;
            let req = edit_request(row, EditField::Subgroup, &label, &d.reason, ctx, run_id)
                .map_err(|e| match e {
                    EditRefusal::Unchanged => "The site is already in that rule group.".to_string(),
                    other => other.message(),
                })?;
            Ok(DetailWrite::Edit {
                done: split_done_message(&label),
                req,
            })
        }
        DetailMode::Check(d) => {
            check_write(d, row, run_id).map(|w| DetailWrite::Check(Box::new(w)))
        }
        DetailMode::Answer(d) => answer_write(d, row).map(DetailWrite::Answer),
        DetailMode::Add(d) => add_request(d).map(DetailWrite::Add),
        DetailMode::Ack(d) => {
            let (decision_id, req) =
                client_ack_request(row, &d.by, &d.note).map_err(|e| e.message().to_string())?;
            Ok(DetailWrite::Ack { decision_id, req })
        }
        DetailMode::ThrowOut(d) => {
            let reason = d.reason.trim();
            if reason.is_empty() {
                return Err(match d.choice {
                    ThrowOutChoice::PutBack => {
                        "A reason is required to put this row back into review.".to_string()
                    }
                    ThrowOutChoice::Confirm => {
                        "A reason is required to confirm the engine was right to throw this row out."
                            .to_string()
                    }
                });
            }
            let (state, done) = match d.choice {
                ThrowOutChoice::PutBack => (
                    DecisionState::EngineRestored,
                    "Put back into review. It is held from export until you decide it.",
                ),
                ThrowOutChoice::Confirm => (
                    DecisionState::FalsePositive,
                    "Confirmed: the engine was right to throw it out. It stays out of the client package.",
                ),
            };
            Ok(DetailWrite::Decision {
                req: decision_request(row, state, reason, run_id),
                done: done.to_string(),
            })
        }
    }
}

// ── The undo bar ──────────────────────────────────────────────────────────────────────────

/// What the undo bar reverses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoAction {
    /// Discard the edit with this id ("Undo edit").
    DiscardEdit(String),
    /// Revoke the decision with this id (a merge, a reapplied decision).
    RevokeDecision(String),
    /// Take back the last step of these checks: their answer, or the checks with everything written
    /// with them.
    Checks(camerata_api_types::checks::wire::ChecksReq),
}

/// The words of an undo bar once its undo was pressed (one short line, so the bar keeps its height).
pub const UNDONE_MESSAGE: &str = "Undone.";

/// The five second undo bar of the detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailUndo {
    pub action: UndoAction,
    pub message: String,
    pub armed_at_ms: u64,
    /// Set once the undo was pressed: the bar stays in place, spent (#779).
    pub used: bool,
    /// Set once the undo's write succeeded: only then do the words say "Undone.".
    pub done: bool,
}

impl DetailUndo {
    pub fn new(action: UndoAction, message: String, now_ms: u64) -> Self {
        Self {
            action,
            message,
            armed_at_ms: now_ms,
            used: false,
            done: false,
        }
    }

    /// The bar after its undo was pressed: no live window, nothing left to press. The words stay
    /// as they were until the write succeeds (`mark_undone`): a failed undo must not claim one.
    pub fn spend(&mut self) {
        self.used = true;
    }

    /// The undo's write succeeded: the words become "Undone." (one short line, so the height
    /// holds).
    pub fn mark_undone(&mut self) {
        self.done = true;
        self.message = UNDONE_MESSAGE.to_string();
    }

    /// The button's label.
    pub fn button(&self) -> &'static str {
        match self.action {
            UndoAction::DiscardEdit(_) => "Undo edit",
            UndoAction::RevokeDecision(_) | UndoAction::Checks(_) => "Undo",
        }
    }

    /// Whole seconds left in the window at `now_ms`, or `None` once it has closed.
    pub fn seconds_left(&self, now_ms: u64) -> Option<u64> {
        if self.used {
            return None;
        }
        let spent = now_ms.saturating_sub(self.armed_at_ms);
        (spent < UNDO_WINDOW_MS).then(|| (UNDO_WINDOW_MS - spent).div_ceil(1000))
    }
}

// ── Keys ──────────────────────────────────────────────────────────────────────────────────

/// A key on a focused site that opens a form (spec section 11, "Detail").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailKey {
    /// `E`: edit a field (then its letter).
    Edit,
    /// `M`: merge into.
    Merge,
    /// `A`: add a finding.
    Add,
    /// `U`: split to a sub-group.
    Split,
    /// `D`: depends on a check. After `E` the letter is the Detail's.
    Check,
}

/// The detail key a press is, in either case.
pub fn detail_key(key: &str) -> Option<DetailKey> {
    match key.to_ascii_lowercase().as_str() {
        "e" => Some(DetailKey::Edit),
        "m" => Some(DetailKey::Merge),
        "a" => Some(DetailKey::Add),
        "u" => Some(DetailKey::Split),
        "d" => Some(DetailKey::Check),
        _ => None,
    }
}

/// What a press means while the pane waits for a field's letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordPress {
    Field(EditField),
    Cancel,
    /// Not a field letter: the press is ignored and the pane keeps waiting.
    Ignore,
}

/// The press after `E`.
pub fn chord_press(key: &str) -> ChordPress {
    if key == "Escape" {
        return ChordPress::Cancel;
    }
    field_for_chord(key).map_or(ChordPress::Ignore, ChordPress::Field)
}

/// A summary of a row's edits by field, oldest first, for the export checks and the tests.
pub fn applied_by_field(row: &SiteRow) -> BTreeMap<&'static str, String> {
    let mut out = BTreeMap::new();
    for e in row.edits.iter().filter(|e| !e.stale) {
        out.insert(e.field.wire_name(), e.new.clone());
    }
    out
}

#[cfg(test)]
mod tests;
