//! Stage 2, the group reviewer (review tree design 4.2, 4.3, 4.4 and A5, A8, A9, A13).
//!
//! Stage 1 rates each site. Stage 2 is the architect's first reader of each rule: one
//! structured call per rule node writes the summary the architect reads at that node, sorts the
//! members into sub-groups by shared cause, marks the sites that do not belong with the rest and
//! picks the sites he must look at himself, each with one reason from a closed list. The
//! escalation formula ([`crate::review_tree::rank_candidates_with`]) then decides how many of those
//! reach his queue.
//!
//! # What the model may and may not do
//!
//! * It never removes a site. Every member index is in exactly one sub-group; an index the reply
//!   leaves out lands in the rule's `unplaced` sub-group and is named in the ledger, and an index
//!   the reply invents is counted and ignored. A chunk the model could not be read for keeps the
//!   placement the grouping pass gave it.
//! * It never overwrites stage 1. A disagreement is stored beside stage 1's answer, whose value
//!   is read from the row, not from the reply.
//! * It never writes a count. The numbers shown beside a summary come from the tree; a number the
//!   prose states is checked against it, and a site that differs from the stated cause but is not
//!   named in the summary is flagged (A9).
//! * Every field of its reply has a home on a row or in a node's summary
//!   ([`STAGE2_FIELD_HOMES`]); the reply schema has no field without one, and is closed.
//!
//! # How it runs
//!
//! Through the shared batch runner ([`super::stage_batch::run_stage`]) in `Parallel` mode,
//! because the architect is waiting on it: AIMD concurrency, a pause on a 429 or an overloaded
//! answer, one re-ask of a reply that was turned down. A node over [`MAX_CHUNK_MEMBERS`] members
//! is split along its sub-group hints and gets one more short call for the rule-level summary.
//! Every request passes `ensure_request_fits` (A7): a chunk that is too big is split further, and
//! one that cannot be made to fit is a failed part, never sent.
//!
//! The model comes only from the `--group-review-model` flag or the project setting
//! ([`resolve_group_review_model`]); this stage reads no environment variable.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::review::{DisagreementField, EscalationReason, OutlierReason};

use super::stage_batch::{
    self, run_stage, ItemReject, StageCtx, StageFeedback, StageItems, StageSettings,
};
use super::*;
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::{Finding, ScanReport};
use crate::review_tree::{
    is_thrown_out_id, rank_candidates_with, NodeEscalation, NodeLevel, Outlier, OutlierBy,
    RankSettings, ReviewTree, TextSource, TreeNode,
};

/// The most members one stage 2 call is asked about. A bigger rule is read in chunks cut
/// along its sub-group hints, plus one short rule-level summary call.
pub const MAX_CHUNK_MEMBERS: usize = 150;

/// The ledger stage name of the group review.
pub const STAGE_SAMPLE_NAME: &str = "ai-group-review";

/// Output tokens budgeted per member of a chunk: the member's index in a sub-group, its share of
/// the sub-group summaries and of the outlier, escalation and disagreement entries.
pub(super) const OUTPUT_TOKENS_PER_MEMBER: u32 = 40;

/// The longest stage 1 reason a member line carries, in characters.
const REASON_CHARS: usize = 200;

/// Where every field of the stage 2 reply lands. The reply schema
/// ([`reply_schemas::stage2_reply_schema`]) has exactly these fields and no others; a test pins
/// that, so a field cannot be added to the schema without a home.
pub const STAGE2_FIELD_HOMES: &[(&str, &str)] = &[
    ("summary", "TreeNode.summary of the rule node"),
    (
        "subgroups[].label",
        "TreeNode.label of the rule group, and Finding.review.subgroup_label of its members",
    ),
    (
        "subgroups[].cause",
        "TreeNode.cause of the rule group, and Finding.review.subgroup_cause of its members",
    ),
    (
        "subgroups[].summary",
        "TreeNode.summary of the rule group, the text the architect reads at it (A15)",
    ),
    (
        "subgroups[].why_business",
        "TreeNode.why_business of the rule group, the Fix plan's business reason and the PDF's",
    ),
    (
        "subgroups[].why_technical",
        "TreeNode.why_technical of the rule group, the Fix plan's technical reason",
    ),
    (
        "subgroups[].members[]",
        "TreeNode.members of the rule group, and Finding.group_path of each member",
    ),
    (
        "outliers[].index",
        "TreeNode.outliers[].key on the rule group the site is in",
    ),
    (
        "outliers[].reason",
        "TreeNode.outliers[].reason, and Finding.review.outlier_reason",
    ),
    (
        "outliers[].why",
        "TreeNode.outliers[].why, and Finding.review.outlier_why",
    ),
    (
        "escalations[].index",
        "ReviewTree.candidates[].key, and the row it names",
    ),
    (
        "escalations[].reason",
        "ReviewTree.candidates[].reason, and Finding.review.escalation_reason",
    ),
    (
        "escalations[].rank",
        "ReviewTree.candidates[].stage2_rank, and Finding.review.stage2_rank",
    ),
    (
        "escalations[].why",
        "ReviewTree.candidates[].why, and Finding.review.escalation_why",
    ),
    (
        "disagreements[].index",
        "Finding.review.stage2_disagreement on the row it names",
    ),
    (
        "disagreements[].field",
        "Finding.review.stage2_disagreement[].field",
    ),
    (
        "disagreements[].stage1",
        "Finding.review.stage2_disagreement[].stage1, read from the row",
    ),
    (
        "disagreements[].mine",
        "Finding.review.stage2_disagreement[].mine",
    ),
    (
        "disagreements[].why",
        "Finding.review.stage2_disagreement[].why",
    ),
];

// ── The model ──────────────────────────────────────────────────────────────────────────────

/// The group reviewer's model: the pick (the `--group-review-model` flag or the project
/// setting), else the built-in default ([`camerata_api_types::project::STAGE2_DEFAULT_MODEL`]).
/// Never the environment.
pub fn resolve_group_review_model(pick: Option<&str>) -> String {
    pick.map(str::trim).filter(|m| !m.is_empty()).map_or_else(
        || camerata_api_types::project::STAGE2_DEFAULT_MODEL.to_string(),
        str::to_string,
    )
}

// ── The prompts ────────────────────────────────────────────────────────────────────────────

/// The system prompt of a rule-group call. It frames the model as the architect's first reader of
/// the group, says in plain words how the architect works, names the closed lists and what each
/// field means. It names no model and asks for no confidence, so it works for any capable one.
pub fn group_review_system_prompt() -> String {
    let mut p = String::from(
        "You are the group reviewer, the architect's first reader of this rule group. He will see \
         every site.\n\n\
         How the architect works. He reviews patterns, not every site: he reads a summary at each \
         group, and goes down to single sites only where it matters. He sees everything, so \
         nothing you say hides a site from him. Your job is to decide what needs his attention \
         most, and why. You never remove a site: every site you are shown stays in the report \
         whatever you say about it.\n\n\
         A per-site reviewer has already read each site on its own and rated it: its severity, \
         whether it is real (`yes`, `no`, or `unclear` when the code it was shown did not settle \
         it), the effort to fix it, and a one-line reason. You are reading the whole group at \
         once, so you can see what it could not: which sites share a cause, which do not belong \
         with the rest, and which differ.\n\n\
         Decide what in this group needs his attention most and why, in his words: a summary he \
         can read at the rule, the sub-groups by shared cause, each with a summary of its own \
         (the sub-group is the unit he reviews), the sites that do not belong with \
         the rest and the sites he must look at himself, each with one reason from the closed \
         list. You may disagree with the per-site reviewer and must say why. You cannot remove a \
         site.\n\n\
         Answer with one JSON object and nothing else:\n\
         {\"summary\": \"...\",\n \
         \"subgroups\": [{\"label\": \"...\", \"cause\": \"...\", \"summary\": \"...\", \"why_business\": \"...\", \"why_technical\": \"...\", \"members\": [index, ...]}],\n \
         \"outliers\": [{\"index\": i, \"reason\": \"<outlier reason>\", \"why\": \"...\"}],\n \
         \"escalations\": [{\"index\": i, \"reason\": \"<escalation reason>\", \"rank\": n, \"why\": \"...\"}],\n \
         \"disagreements\": [{\"index\": i, \"field\": \"severity\" or \"real\", \"stage1\": \"...\", \"mine\": \"...\", \"why\": \"...\"}]}\n\n\
         Rules for each part.\n\
         - summary: what the architect reads at the rule, across its sub-groups. Say what the \
         sites have in common, what is wrong, and what he should do about it. In the summary, \
         name every site that does not share the cause you state, by its `path:line` exactly as \
         listed, and mark each one as an outlier. Do not state how many sites there are, or how \
         many share a cause: the report counts them itself, and a count in your prose is \
         checked against it.\n\
         - subgroups: sort the sites by shared cause. Every index you were given goes in exactly \
         one sub-group. The hint sub-groups below are a starting point from simple shared-cause \
         tests; keep them, merge them or split them as the code warrants. `label` is a few words, \
         `cause` is one sentence that says why these sites belong together. `summary` is what he \
         reads at this sub-group: what its sites share, the fix once, and the sites that differ \
         from the rest of it, each named by its `path:line` exactly as listed and marked as an \
         outlier. The same rule holds: name every site that does not share the stated cause, and \
         do not state how many sites there are. `why_business` and `why_technical` are written \
         for the client, not for the architect: no `path:line`, no outlier marks, no counts and no \
         mention of the architect. `why_business` says why this matters to the client's \
         business: what can go wrong for the product, its data, its users or the people who work \
         on it, and when it starts to matter. Pick the one consequence that fits. Say what can \
         happen, never what will happen, and give no figures, times or costs the code does not \
         show. `why_technical` says what breaks and under what conditions.\n\
         - outliers: the sites that do not belong with the rest of their sub-group, each with a \
         reason from the outlier list and a one-line why. An outlier mark alone never puts a \
         site in the architect's queue.\n\
         - escalations: the sites he must look at himself, each with one reason from the \
         escalation list, a rank (1 is the one to see first in this group) and a one-line why. \
         Escalate sparingly: the architect has a limited number of minutes, and a list of \
         everything is a list of nothing; but never hold back a real flaw that fits one of the \
         first six reasons below. One reason per site.\n\
         - disagreements: where you disagree with the per-site reviewer. `field` is `severity` \
         (critical, high, medium or low) or `real` (yes, no or unclear); `stage1` is the \
         per-site reviewer's value and `mine` is yours. Say why.\n\n\
         If the group is shown in parts, place only the sites listed in this part.\n\n\
         ",
    );
    p.push_str(crate::client_wording::CLIENT_WORDS_LINE);
    p.push_str("\n\nThe escalation reasons, most urgent first:\n");
    for r in EscalationReason::ALL {
        p.push_str(&format!("- {}: {}\n", r.as_str(), escalation_meaning(r)));
    }
    p.push_str("\nThe outlier reasons:\n");
    for r in OutlierReason::ALL {
        p.push_str(&format!("- {}: {}\n", r.as_str(), outlier_meaning(r)));
    }
    p
}

fn escalation_meaning(r: EscalationReason) -> &'static str {
    match r {
        EscalationReason::UnauthenticatedReach => "someone with no login can reach the flaw",
        EscalationReason::SecretExposure => "a secret or a credential is exposed",
        EscalationReason::DataLoss => "the flaw can destroy or corrupt data",
        EscalationReason::CrossTenant => "one customer's data can be reached by another customer",
        EscalationReason::AuthorizationBypass => {
            "a caller can act without the right ownership or role check"
        }
        EscalationReason::Injection => {
            "input reaches an interpreter (SQL, shell, template, stored XSS)"
        }
        EscalationReason::ConflictingVerdicts => {
            "you and the per-site reviewer disagree on whether it is real, or by two or more \
             severity levels (a disagreement you record escalates the site by this reason \
             automatically)"
        }
        EscalationReason::LikelyFalseAlarmAtHighSeverity => {
            "it is rated high or critical but looks like a false alarm"
        }
        EscalationReason::OutlierInGroup => {
            "it differs from the rest of its group in a way the architect should judge"
        }
        EscalationReason::RuleMisfit => "the rule is the wrong lens for this site",
        EscalationReason::EvidenceUnverified => {
            "the quoted code was not found in the file (the report adds this itself)"
        }
        EscalationReason::NeedsMoreCode => "the answer depends on code neither reviewer was shown",
    }
}

fn outlier_meaning(r: OutlierReason) -> &'static str {
    match r {
        OutlierReason::SeverityRaiseHeld => {
            "the per-site reviewer wanted a higher severity and was held at the original"
        }
        OutlierReason::DifferentObject => "it concerns a different object than the rest",
        OutlierReason::DifferentConstruct => "it uses a different code construct than the rest",
        OutlierReason::OnlySiteInFile => "it is the only site in its file",
        OutlierReason::Stage2Outlier => "it does not belong with the rest, for another reason",
        OutlierReason::PreconditionAdded => {
            "its explanation adds a precondition the code does not show"
        }
        OutlierReason::UnverifiedName => {
            "its explanation names something not found in the evidence"
        }
        OutlierReason::FixUngrounded => "its fix names something not found in the repository",
        OutlierReason::Contradiction => "its fix contradicts its own explanation",
        OutlierReason::EvidenceUnverified => "its quoted code was not found in the file",
        OutlierReason::InTestCode => "it is in test code",
        OutlierReason::CouldBeIntentional => "it could be deliberate",
        OutlierReason::MethodologyLeak => "its text names the audit tool or process",
    }
}

/// The line added to both stage 2 prompts on the CLI backend. There the model is Claude Code with
/// every tool switched off, and one reply on a real run was a transcript of tool calls instead of
/// the JSON object (nothing ran). It is a suffix, so the base prompt stays the prefix of the
/// full one.
pub(crate) const NO_TOOLS_LINE: &str = "\nNo tools exist in this conversation. You cannot read \
    files or run commands, and a tool call you write does nothing. Your whole reply is the one \
    JSON object described above, with no tool call, no transcript and no text before or after \
    it.\n";

/// The group reviewer's system prompt for the backend in use.
pub(crate) fn group_review_system_prompt_for(cli_backend: bool) -> String {
    let mut p = group_review_system_prompt();
    if cli_backend {
        p.push_str(NO_TOOLS_LINE);
    }
    p
}

/// The rule-level summary prompt for the backend in use.
pub(crate) fn rule_summary_system_prompt_for(cli_backend: bool) -> String {
    let mut p = rule_summary_system_prompt();
    if cli_backend {
        p.push_str(NO_TOOLS_LINE);
    }
    p
}

/// The system prompt of the rule-level summary call.
pub(crate) fn rule_summary_system_prompt() -> String {
    String::from(
        "You are the group reviewer, the architect's first reader of this rule group. The group \
         was too large to read at once, so it was read in parts. Each part has a summary and the \
         sub-groups it was sorted into. Write the one summary the architect reads at the rule: \
         what the sites have in common, what is wrong, and what he should do about it. He reviews \
         patterns, not every site, and he sees everything; you decide what needs his attention \
         most. In the summary, name every site that does not share the cause you state, by its \
         `path:line` exactly as listed. Do not state how many sites there are or how many share a \
         cause: the report counts them itself, and a count in your prose is checked against it.\n\n\
         Answer with one JSON object and nothing else: {\"summary\": \"...\"}\n",
    )
}

// ── Reading a reply ────────────────────────────────────────────────────────────────────────

/// A reply from the group reviewer, read and checked against the closed lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage2Reply {
    pub summary: String,
    pub subgroups: Vec<ReplySubgroup>,
    pub outliers: Vec<ReplyOutlier>,
    pub escalations: Vec<ReplyEscalation>,
    pub disagreements: Vec<ReplyDisagreement>,
    /// Why each sub-group that could not be read was left out ([`Stage2Reply::parse_in_part`]).
    /// The sites no other sub-group names keep the placement the grouping gave them.
    pub subgroups_left_out: Vec<String>,
    /// Why each outlier that could not be read was left out.
    pub outliers_left_out: Vec<String>,
    /// The site each remark that was left out is about: `None` when the remark does not say it
    /// readably.
    pub sites_left_out: Vec<Option<usize>>,
    /// Why each business or technical reason that could not be read was left out. Its sub-group
    /// counts without it.
    pub reasons_left_out: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplySubgroup {
    pub label: String,
    pub cause: String,
    /// What the architect reads. Reviewer-only: no client file carries it.
    pub summary: String,
    /// Why it matters to the client's business; empty when the reply left it out.
    pub why_business: String,
    /// Why it matters technically; empty when the reply left it out.
    pub why_technical: String,
    pub members: Vec<usize>,
    /// The reply was a lone sub-group with no `members`; [`Stage2Reply::fill_omitted_members`]
    /// gives it every index of the part.
    pub members_omitted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyOutlier {
    pub index: usize,
    pub reason: OutlierReason,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyEscalation {
    pub index: usize,
    pub reason: EscalationReason,
    /// The order within the group, 1 first. 0 when the reply left it out (see `rank_defaulted`):
    /// the tree sorts rank 0 after every ranked escalation and keeps the engine's order among
    /// them.
    pub rank: u32,
    /// The reply gave no `rank`; the engine's order stands and the ledger says so.
    pub rank_defaulted: bool,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyDisagreement {
    pub index: usize,
    pub field: DisagreementField,
    pub stage1: String,
    pub mine: String,
    pub why: String,
}

type Obj = serde_json::Map<String, serde_json::Value>;

/// `value` as an object with exactly the fields `allowed` (all required).
fn exact_object<'v>(
    value: &'v serde_json::Value,
    allowed: &[&str],
    at: &str,
) -> Result<&'v Obj, String> {
    object_with(value, allowed, &[], at)
}

/// `value` as an object whose fields are `required` plus any of `optional`.
fn object_with<'v>(
    value: &'v serde_json::Value,
    required: &[&str],
    optional: &[&str],
    at: &str,
) -> Result<&'v Obj, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| format!("{at} is not an object"))?;
    for key in obj.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err(format!(
                "{at} has a field the schema does not have: `{key}`"
            ));
        }
    }
    for key in required {
        if !obj.contains_key(*key) {
            return Err(format!("{at} is missing the field `{key}`"));
        }
    }
    Ok(obj)
}

fn text_of(obj: &Obj, key: &str, at: &str) -> Result<String, String> {
    obj[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{at}.{key} is not a string"))
}

/// A text field the reviewer wrote for the client to read, redacted on the way in. Every parse
/// of a reply (a live one, a stored one a resume replays) goes through here, so no summary,
/// label, cause or reason reaches the tree or a row with a secret in it. The same detector the
/// release gate runs does the redacting, so what ships passes the gate.
fn prose_of(obj: &Obj, key: &str, at: &str) -> Result<String, String> {
    text_of(obj, key, at).map(|text| {
        // Redacted first, then rewritten for the client: no em dash, no en dash, no
        // multiplication sign, and a problem in a whole file is "whole file", not `path:0`.
        crate::report_export::client_prose(&camerata_secrets::redact_str_for_client(&text))
    })
}

/// An optional client text: missing, null or blank reads as empty, never as a failed reply. A
/// value that is no text cannot be read, like any other field: something was said and is not lost
/// in silence.
fn optional_prose_of(obj: &Obj, key: &str, at: &str) -> Result<String, String> {
    match obj.get(key) {
        None | Some(serde_json::Value::Null) => Ok(String::new()),
        Some(_) => prose_of(obj, key, at).map(|text| text.trim().to_string()),
    }
}

fn index_of(obj: &Obj, key: &str, at: &str) -> Result<usize, String> {
    obj[key]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("{at}.{key} is not a whole number from zero up"))
}

fn array_of<'v>(obj: &'v Obj, key: &str) -> Result<&'v Vec<serde_json::Value>, String> {
    obj[key]
        .as_array()
        .ok_or_else(|| format!("`{key}` is not an array"))
}

/// One sub-group of a reply that holds `count` of them. With `reasons_left_out` a business or
/// technical reason that cannot be read is left out and said there; without it, and when the reason
/// may be an escalation in the wrong place, it turns the sub-group down.
fn read_subgroup(
    v: &serde_json::Value,
    i: usize,
    count: usize,
    mut reasons_left_out: Option<&mut Vec<String>>,
) -> Result<ReplySubgroup, String> {
    let at = format!("subgroups[{i}]");
    let lone = count == 1;
    let o = object_with(
        v,
        &["label", "cause", "summary"],
        &["why_business", "why_technical", "members"],
        &at,
    )?;
    // Only a lone sub-group may leave `members` out; with two or more it is required.
    let members_omitted = lone && !o.contains_key("members");
    if !lone && !o.contains_key("members") {
        return Err(format!("{at} is missing the field `members`"));
    }
    let members = if members_omitted {
        Vec::new()
    } else {
        array_of(o, "members")
            .map_err(|e| format!("{at}: {e}"))?
            .iter()
            .map(|m| {
                m.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| format!("{at}.members holds a value that is not an index"))
            })
            .collect::<Result<Vec<usize>, String>>()?
    };
    let (label, cause, summary) = (
        prose_of(o, "label", &at)?,
        prose_of(o, "cause", &at)?,
        prose_of(o, "summary", &at)?,
    );
    // Read last: a sub-group that is turned down is said once.
    let mut reason_of = |key: &str| match (
        optional_prose_of(o, key, &at),
        reasons_left_out.as_deref_mut(),
    ) {
        (Err(why), Some(left_out)) if !may_be_a_judgement(Some(&bare(key)), &o[key], &[]) => {
            left_out.push(why);
            Ok(String::new())
        }
        (read, _) => read,
    };
    Ok(ReplySubgroup {
        label,
        cause,
        summary,
        why_business: reason_of("why_business")?,
        why_technical: reason_of("why_technical")?,
        members,
        members_omitted,
    })
}

fn read_outlier(v: &serde_json::Value, i: usize) -> Result<ReplyOutlier, String> {
    let at = format!("outliers[{i}]");
    let o = exact_object(v, &["index", "reason", "why"], &at)?;
    let reason_name = text_of(o, "reason", &at)?;
    let reason = OutlierReason::parse(&reason_name)
        .ok_or_else(|| format!("{at}.reason `{reason_name}` is not on the outlier list"))?;
    Ok(ReplyOutlier {
        index: index_of(o, "index", &at)?,
        reason,
        why: prose_of(o, "why", &at)?,
    })
}

/// What could not be read of a reply and was left out.
#[derive(Default)]
struct LeftOut {
    /// Why, for each item.
    why: Vec<String>,
    /// The site each item is about, where the item says it readably.
    sites: Vec<Option<usize>>,
}

/// The items of a list that can be read, and what was left out. With `in_part` false the first
/// item that cannot be read turns the whole reply down. So does one that may be an escalation or a
/// disagreement in the wrong list ([`may_be_a_judgement`]): left out, it would take a site the
/// architect must look at out of the queue unseen. `titles` are the fields of prose a model may
/// give an item of this list in place of the real ones.
fn read_items<T>(
    values: &[serde_json::Value],
    in_part: bool,
    titles: &[&str],
    mut read: impl FnMut(&serde_json::Value, usize) -> Result<T, String>,
) -> Result<(Vec<T>, LeftOut), String> {
    let (mut items, mut left_out) = (Vec::new(), LeftOut::default());
    for (i, v) in values.iter().enumerate() {
        match read(v, i) {
            Ok(item) => items.push(item),
            Err(why) if in_part && may_be_a_judgement(None, v, titles) => {
                return Err(format!(
                    "{why}, and it looks like an escalation or a disagreement, which belongs in \
                     the list of that name"
                ))
            }
            Err(why) if in_part => {
                left_out.why.push(why);
                left_out.sites.push(site_named_by(v));
            }
            Err(why) => return Err(why),
        }
    }
    Ok((items, left_out))
}

/// The index an item that cannot be read is about: its `index`, as a number or as a text of one.
fn site_named_by(v: &serde_json::Value) -> Option<usize> {
    let index = v
        .as_object()?
        .iter()
        .find(|(key, _)| bare(key) == "index")?
        .1;
    match index {
        serde_json::Value::String(text) => text.trim().parse().ok(),
        n => usize::try_from(n.as_u64()?).ok(),
    }
}

/// The fields of a sub-group or an outlier that hold prose. Their words prove nothing.
const PROSE_FIELDS: [&str; 6] = [
    "label",
    "cause",
    "summary",
    "why",
    "whybusiness",
    "whytechnical",
];

/// More fields of prose a sub-group may come with in place of its own.
const SUBGROUP_TITLES: [&str; 6] = ["title", "name", "description", "note", "fix", "impact"];

/// The lists of a reply, and the fields only an escalation or a disagreement has. A severity or a
/// verdict of its own on a site is a disagreement too.
const JUDGEMENT_FIELDS: [&str; 8] = [
    "outlier", "outliers", "rank", "field", "stage1", "mine", "severity", "real",
];

/// Whether an item that cannot be read may hold an escalation or a disagreement: a field of
/// theirs, whatever it holds, or an escalation reason ([`names_an_escalation`]) anywhere but in the
/// prose. In doubt it may: the reply is then turned down and asked for again, and nothing is lost.
fn may_be_a_judgement(field: Option<&str>, v: &serde_json::Value, titles: &[&str]) -> bool {
    match v {
        serde_json::Value::Object(o) => o.iter().any(|(key, v)| {
            let key = bare(key);
            JUDGEMENT_FIELDS.contains(&key.as_str())
                || key.contains("escalat")
                || key.contains("disagree")
                || match v.as_str().filter(|_| titles.contains(&key.as_str())) {
                    Some(text) => asks_for_a_judgement(text),
                    // The titles are fields of the item itself, not of what it holds.
                    None => may_be_a_judgement(Some(&key), v, &[]),
                }
        }),
        serde_json::Value::Array(items) => {
            items.iter().any(|v| may_be_a_judgement(field, v, titles))
        }
        serde_json::Value::String(text) => {
            if field.is_some_and(|f| PROSE_FIELDS.contains(&f)) {
                return false;
            }
            // An item written as a text that is itself JSON.
            if let Ok(v @ (serde_json::Value::Object(_) | serde_json::Value::Array(_))) =
                serde_json::from_str(text)
            {
                return may_be_a_judgement(field, &v, titles);
            }
            names_an_escalation(text, field)
        }
        _ => false,
    }
}

/// Whether `text` in `field` names an escalation reason. Some of the names are ordinary words
/// (`injection`), so in a sentence only a name written as one counts (`data_loss`), and a text that
/// is nothing but the name counts however it is written (`Data Loss`). In the field that holds the
/// reason a part of the text set off by a sign is such a text too (`injection: user input reaches
/// the query`). No field is a text that stands for an item of the list by itself: there any word
/// counts. Paths and rule ids speak of no reason.
fn names_an_escalation(text: &str, field: Option<&str>) -> bool {
    let all = bare(text);
    // First, because a name can be on both lists.
    if OutlierReason::ALL.iter().any(|r| bare(r.as_str()) == all) {
        return false;
    }
    if all.contains("escalat") || all.contains("disagree") {
        return true;
    }
    let holds_the_reason = matches!(field, Some("reason" | "reasons" | "type"));
    if is_escalation_name(&all) || (holds_the_reason && a_part_is_an_escalation_name(text)) {
        return true;
    }
    let one_token = text.split_whitespace().count() == 1;
    let one_name = text.trim().chars().all(is_name_char);
    text.split_whitespace()
        .filter(|token| !is_rule_id(token))
        .filter(|token| holds_the_reason || !is_path(token, one_token))
        .flat_map(|token| token.split(|c| !is_name_char(c)))
        .any(|word| {
            (one_name || field.is_none() || word.contains('_')) && holds_an_escalation_name(word)
        })
}

/// Whether a text of prose asks for a judgement in words: `escalate site 4: data_loss`. The noun is
/// left alone, because `privilege escalation` is a kind of problem.
fn asks_for_a_judgement(text: &str) -> bool {
    let small = text.to_ascii_lowercase();
    (small.contains("escalate") || small.contains("disagree"))
        && (a_part_is_an_escalation_name(text)
            || text
                .split(|c| !is_name_char(c))
                .any(|word| word.contains('_') && holds_an_escalation_name(word)))
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Whether `bare` ([`bare`]) is exactly the name of an escalation reason.
fn is_escalation_name(bare_text: &str) -> bool {
    EscalationReason::ALL
        .iter()
        .any(|r| bare(r.as_str()) == bare_text)
}

fn holds_an_escalation_name(word: &str) -> bool {
    let word = bare(word);
    EscalationReason::ALL
        .iter()
        .any(|r| word.contains(&bare(r.as_str())))
}

/// Whether one of the parts of `text` that a sign sets off is exactly an escalation name.
fn a_part_is_an_escalation_name(text: &str) -> bool {
    [" - ", " \u{2013} ", " \u{2014} "]
        .iter()
        .fold(text.to_string(), |text, dash| text.replace(dash, ";"))
        .split([':', ';', ',', '(', ')', '/', '.', '\n'])
        .any(|part| is_escalation_name(&bare(part)))
}

/// Whether `token` is a file path, with or without a line (`src/data_loss/job.ts:4`). A name with no
/// folder counts only when it is the whole text (`alone`): `data_loss.rows` in a sentence is none.
fn is_path(token: &str, alone: bool) -> bool {
    let token = token.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let path = token.trim_end_matches(|c: char| c.is_ascii_digit() || c == ':' || c == '-');
    // An extension may end in a digit itself (`.mp3`), so both forms are tried.
    [token, path].iter().any(|path| {
        path.rsplit_once('.').is_some_and(|(before, ext)| {
            (alone || before.contains('/'))
                && (1..=5).contains(&ext.len())
                && ext.starts_with(|c: char| c.is_ascii_lowercase())
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
        })
    })
}

/// Whether `token` is the id of a rule (`SEC-NO-SQL-INJECTION-1`) and not a reason with a number.
fn is_rule_id(token: &str) -> bool {
    let token = token.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    token.rsplit_once('-').is_some_and(|(name, number)| {
        !number.is_empty()
            && number.chars().all(|c| c.is_ascii_digit())
            && name.contains('-')
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
            && !is_escalation_name(&bare(name))
    })
}

/// The letters and digits of `name`, in small letters.
fn bare(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

const SEVERITY_LABELS: [&str; 4] = ["critical", "high", "medium", "low"];
const REAL_LABELS: [&str; 3] = ["yes", "no", "unclear"];

/// The JSON object of a reply. The span from the first brace to the last is read first (a fence
/// or prose around one object). When that is not one object, the top-level `{...}` blocks are
/// tried, and only the final one counts: a model that wrote a malformed object and then a
/// corrected one means the corrected one, and a valid object followed by a malformed correction
/// is refused, never read as the stale first one. A reply with no readable object is refused, and the
/// refusal says where the JSON broke.
fn reply_object(raw: &str) -> Result<serde_json::Value, String> {
    match read_object(raw) {
        Ok(v) => Ok(v),
        // Only a reply that did not read gets the one narrow repair; a reply that still fails
        // is refused with the original message.
        Err(first) => match repair_stray_reason_colon(raw) {
            Some(fixed) => read_object(&fixed).map_err(|_| first),
            None => Err(first),
        },
    }
}

/// The model sometimes writes a colon (and maybe an empty string) after a known reason value,
/// as in `"reason": "needs_more_code": "", "rank": 2`. Rewrites exactly that, for the known
/// escalation and outlier reason names, into `"reason": "needs_more_code", "rank": 2`.
/// `None` when nothing matched.
fn repair_stray_reason_colon(raw: &str) -> Option<String> {
    let names: Vec<&str> = EscalationReason::ALL
        .iter()
        .map(|r| r.as_str())
        .chain(OutlierReason::ALL.iter().map(|r| r.as_str()))
        .collect();
    let pattern = format!(
        r#"("reason"\s*:\s*"(?:{})")\s*:\s*(?:""\s*)?,?"#,
        names
            .iter()
            .map(|n| regex::escape(n))
            .collect::<Vec<_>>()
            .join("|")
    );
    let re = regex::Regex::new(&pattern).ok()?;
    let fixed = re.replace_all(raw, "$1,");
    (fixed != raw).then(|| fixed.into_owned())
}

fn read_object(raw: &str) -> Result<serde_json::Value, String> {
    let Some(span) = extract_json_object(raw) else {
        return Err("the reply is not a JSON object".to_string());
    };
    let first_error = match serde_json::from_str::<serde_json::Value>(span) {
        Ok(v) if v.is_object() => return Ok(v),
        Ok(_) => return Err("the reply is not a JSON object".to_string()),
        Err(e) => e,
    };
    let (mut depth, mut start, mut in_string, mut escaped) = (0usize, 0usize, false, false);
    let mut last: Option<&str> = None;
    for (i, c) in raw.char_indices() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' if depth > 0 => in_string = true,
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    last = Some(&raw[start..=i]);
                }
            }
            _ => {}
        }
    }
    last.and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok())
        .filter(serde_json::Value::is_object)
        .ok_or_else(|| format!("the reply is not a JSON object ({first_error})"))
}

impl Stage2Reply {
    /// A lone sub-group that left `members` out holds every index this call asked about.
    pub fn fill_omitted_members(&mut self, asked: &[usize]) {
        for sg in self.subgroups.iter_mut().filter(|sg| sg.members_omitted) {
            sg.members = asked.to_vec();
        }
    }

    /// Read a reply. `Err` carries the reason it is turned down: not JSON, a field the schema
    /// does not have, a reason outside the closed lists, a value of the wrong kind. Whether an
    /// index names a member of the group is not judged here (see [`apply_rule`]).
    pub fn parse(raw: &str) -> Result<Self, String> {
        Self::read(raw, false)
    }

    /// Read a reply item by item: a sub-group or an outlier that cannot be read is left out, with
    /// the reason, and the rest counts. Neither can hide anything: every site stays in the report,
    /// a site without a readable sub-group keeps the placement it had, and an outlier mark never
    /// puts a site in the architect's queue. The parts that can are read as strictly as in
    /// [`Self::parse`]: the summary, the escalations and the disagreements, and an item of another
    /// list that may be one of those is never left out. A reply with no readable sub-group at all
    /// is turned down.
    pub fn parse_in_part(raw: &str) -> Result<Self, String> {
        Self::read(raw, true)
    }

    fn read(raw: &str, in_part: bool) -> Result<Self, String> {
        let json = reply_object(raw)?;
        let top = exact_object(
            &json,
            &[
                "summary",
                "subgroups",
                "outliers",
                "escalations",
                "disagreements",
            ],
            "the reply",
        )?;
        let summary = prose_of(top, "summary", "the reply")?;

        let sub_values = array_of(top, "subgroups")?;
        let sub_count = sub_values.len();
        let mut reasons_left_out = Vec::new();
        let (subgroups, subgroups_left_out) =
            read_items(sub_values, in_part, &SUBGROUP_TITLES, |v, i| {
                read_subgroup(v, i, sub_count, in_part.then_some(&mut reasons_left_out))
            })?;
        if subgroups.is_empty() {
            if let Some(why) = subgroups_left_out.why.first() {
                return Err(why.clone());
            }
        }
        let (outliers, outliers_left_out) =
            read_items(array_of(top, "outliers")?, in_part, &[], read_outlier)?;

        let mut escalations = Vec::new();
        for (i, v) in array_of(top, "escalations")?.iter().enumerate() {
            let at = format!("escalations[{i}]");
            // A reply that leaves `rank` out is read, not refused: the rank only orders the
            // escalations of one group, and a refusal costs a whole call (4 of 90 on a real run).
            let o = object_with(v, &["index", "reason", "why"], &["rank"], &at)?;
            let reason_name = text_of(o, "reason", &at)?;
            let reason = EscalationReason::parse(&reason_name).ok_or_else(|| {
                format!("{at}.reason `{reason_name}` is not on the escalation list")
            })?;
            let (rank, rank_defaulted) = match o.get("rank") {
                None | Some(serde_json::Value::Null) => (0, true),
                Some(v) => (
                    v.as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| format!("{at}.rank is not a whole number"))?,
                    false,
                ),
            };
            escalations.push(ReplyEscalation {
                index: index_of(o, "index", &at)?,
                reason,
                rank,
                rank_defaulted,
                why: prose_of(o, "why", &at)?,
            });
        }

        let mut disagreements = Vec::new();
        for (i, v) in array_of(top, "disagreements")?.iter().enumerate() {
            let at = format!("disagreements[{i}]");
            let o = exact_object(v, &["index", "field", "stage1", "mine", "why"], &at)?;
            let field_name = text_of(o, "field", &at)?;
            let field = DisagreementField::parse(&field_name).ok_or_else(|| {
                format!("{at}.field `{field_name}` is neither `severity` nor `real`")
            })?;
            let mine = text_of(o, "mine", &at)?.trim().to_ascii_lowercase();
            let allowed: &[&str] = match field {
                DisagreementField::Severity => &SEVERITY_LABELS,
                DisagreementField::Real => &REAL_LABELS,
            };
            if !allowed.contains(&mine.as_str()) {
                return Err(format!(
                    "{at}.mine `{mine}` is not a {} value",
                    field.as_str()
                ));
            }
            disagreements.push(ReplyDisagreement {
                index: index_of(o, "index", &at)?,
                field,
                stage1: prose_of(o, "stage1", &at)?,
                mine,
                why: prose_of(o, "why", &at)?,
            });
        }

        Ok(Self {
            summary,
            subgroups,
            outliers,
            escalations,
            disagreements,
            // A sub-group is about no single site, so only one that names one is told.
            sites_left_out: subgroups_left_out
                .sites
                .into_iter()
                .filter(Option::is_some)
                .chain(outliers_left_out.sites)
                .collect(),
            reasons_left_out,
            subgroups_left_out: subgroups_left_out.why,
            outliers_left_out: outliers_left_out.why,
        })
    }
}

/// The rule-level summary reply: exactly `{"summary": "..."}`.
pub(crate) fn parse_rule_summary(raw: &str) -> Result<String, String> {
    let json = reply_object(raw)?;
    let o = exact_object(&json, &["summary"], "the reply")?;
    prose_of(o, "summary", "the reply")
}

// ── Chunks ─────────────────────────────────────────────────────────────────────────────────

/// Cut a rule node's members into the chunks one call each is asked about, along the node's
/// sub-group hints: `hints` are the members (by index) of each hint sub-group, in order. A hint
/// sub-group stays whole when it fits; several small ones are packed into a chunk together; one
/// bigger than `limit` is cut in order. Every member is in exactly one chunk and no chunk is
/// bigger than `limit`.
pub fn chunk_plan(hints: &[Vec<usize>], limit: usize) -> Vec<Vec<usize>> {
    let limit = limit.max(1);
    let mut chunks: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for hint in hints {
        if hint.is_empty() {
            continue;
        }
        if hint.len() > limit {
            // Too big to keep whole: close the chunk being filled and cut this one in order.
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
            }
            for piece in hint.chunks(limit) {
                chunks.push(piece.to_vec());
            }
            continue;
        }
        if current.len() + hint.len() > limit {
            chunks.push(std::mem::take(&mut current));
        }
        current.extend_from_slice(hint);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

// ── The summary check (A9) ─────────────────────────────────────────────────────────────────

/// The facts a summary's prose is checked against (A9). All come from the tree and the rows.
#[derive(Debug, Clone, Default)]
pub struct SummaryFacts {
    /// Sites in the rule.
    pub sites: usize,
    /// The size of each sub-group.
    pub subgroup_sizes: Vec<usize>,
    /// Sites with an outlier mark.
    pub outliers: usize,
    /// Sites the group reviewer escalated.
    pub escalations: usize,
    /// Distinct files the sites are in.
    pub files: usize,
    /// Sites no sub-group named.
    pub unplaced: usize,
    /// Members the summary has to name: `(site key, path, line, index)`.
    pub must_name: Vec<(String, String, usize, usize)>,
}

impl SummaryFacts {
    /// Every count the tree can back, so a stated count that matches none of them is a mismatch.
    fn known_counts(&self) -> BTreeSet<usize> {
        let mut known: BTreeSet<usize> = BTreeSet::new();
        known.insert(self.sites);
        known.insert(self.outliers);
        known.insert(self.escalations);
        known.insert(self.files);
        known.insert(self.unplaced);
        known.insert(self.sites.saturating_sub(self.outliers));
        for &size in &self.subgroup_sizes {
            known.insert(size);
            known.insert(self.sites.saturating_sub(size));
        }
        known
    }
}

const NUMBER_WORDS: [(&str, usize); 20] = [
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
    ("twenty", 20),
];

/// The review flags a summary earns against the data (A9): `summary_count_mismatch:<claim>` for a
/// count it states that no count of the tree backs, and `summary_omits_member:<site key>` for a
/// site that differs from the stated cause (an outlier by cause, or one no sub-group named) that
/// the summary does not name by `path:line`, by path or by `#index`.
pub fn check_summary(summary: &str, facts: &SummaryFacts) -> Vec<String> {
    let mut flags: Vec<String> = Vec::new();
    let known = facts.known_counts();
    let re = regex::Regex::new(
        r"(?i)\b(\d[\d,]*|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty)\s+(?:[a-z-]+\s+){0,2}?(sites?|findings?|members?|occurrences?|instances?|locations?|places?|files?|violations?)\b",
    )
    .expect("a static pattern");
    for caps in re.captures_iter(summary) {
        let word = caps[1].to_ascii_lowercase();
        let n = word.replace(',', "").parse::<usize>().ok().or_else(|| {
            NUMBER_WORDS
                .iter()
                .find(|(w, _)| *w == word)
                .map(|(_, n)| *n)
        });
        let Some(n) = n else { continue };
        if !known.contains(&n) {
            let claim = format!("{n} {}", caps[2].to_ascii_lowercase());
            let flag = format!(
                "summary_count_mismatch:{claim} (the report has {} sites)",
                facts.sites
            );
            if !flags.contains(&flag) {
                flags.push(flag);
            }
        }
    }
    for (key, path, line, index) in &facts.must_name {
        let named = summary.contains(&format!("{path}:{line}"))
            || summary.contains(path.as_str())
            || summary.contains(&format!("#{index}"))
            || summary.contains(&format!("[{index}]"));
        if !named {
            flags.push(format!("summary_omits_member:{key}"));
        }
    }
    flags
}

// ── The work: rules, members, hints ──────────────────────────────────────────────────

/// One member of a rule, as the model is told about it.
#[derive(Debug, Clone)]
struct Member {
    /// Its position in the group (the index the model uses).
    idx: usize,
    /// Its row in the report's findings.
    row: usize,
    key: String,
    path: String,
    line: usize,
}

/// A sub-group the grouping pass formed, offered to the model as a hint.
#[derive(Debug, Clone)]
struct Hint {
    label: String,
    cause: Option<String>,
    idxs: Vec<usize>,
}

/// One rule to read.
#[derive(Debug, Clone)]
struct RuleWork {
    node_id: String,
    label: String,
    rule_ids: Vec<String>,
    members: Vec<Member>,
    hints: Vec<Hint>,
    /// The member indexes each call is asked about; set when the requests are planned.
    chunks: Vec<Vec<usize>>,
    /// The id of each call, in the order of `chunks`; set when the requests are planned. It
    /// carries a digest of the call's content, so a stored reply is never applied to a group
    /// whose rows changed since it was asked.
    chunk_ids: Vec<String>,
    /// The id of the rule-level summary call: the node and a digest of the ids of its parts.
    summary_id: String,
}

fn build_works(report: &ScanReport) -> Vec<RuleWork> {
    let Some(tree) = report.tree.as_ref() else {
        return Vec::new();
    };
    let mut works = Vec::new();
    for node in tree
        .nodes
        .iter()
        .filter(|n| n.level == NodeLevel::Rule && !is_thrown_out_id(&n.id))
    {
        let mut rows: Vec<usize> = report
            .findings
            .iter()
            .enumerate()
            .filter(|(_, f)| f.group_path.get(1).map(String::as_str) == Some(node.id.as_str()))
            .map(|(i, _)| i)
            .collect();
        if rows.is_empty() {
            continue;
        }
        rows.sort_by(|&a, &b| {
            let (fa, fb) = (&report.findings[a], &report.findings[b]);
            (&fa.repo, &fa.path, fa.line, &fa.site_key).cmp(&(
                &fb.repo,
                &fb.path,
                fb.line,
                &fb.site_key,
            ))
        });
        let members: Vec<Member> = rows
            .iter()
            .enumerate()
            .map(|(idx, &row)| {
                let f = &report.findings[row];
                Member {
                    idx,
                    row,
                    key: f.site_key.clone(),
                    path: f.path.clone(),
                    line: f.line,
                }
            })
            .collect();
        let idx_of: HashMap<&str, usize> =
            members.iter().map(|m| (m.key.as_str(), m.idx)).collect();
        let mut hints: Vec<Hint> = tree
            .nodes
            .iter()
            .filter(|n| n.level == NodeLevel::Subgroup && n.parent.as_deref() == Some(&node.id))
            .map(|n| Hint {
                label: n.label.clone(),
                cause: n.cause.clone(),
                idxs: n
                    .members
                    .iter()
                    .filter_map(|k| idx_of.get(k.as_str()).copied())
                    .collect(),
            })
            .filter(|h| !h.idxs.is_empty())
            .collect();
        // A member the tree's sub-groups do not list still belongs to a chunk.
        let listed: BTreeSet<usize> = hints.iter().flat_map(|h| h.idxs.iter().copied()).collect();
        let rest: Vec<usize> = (0..members.len()).filter(|i| !listed.contains(i)).collect();
        if !rest.is_empty() {
            hints.push(Hint {
                label: "Not in a sub-group".to_string(),
                cause: None,
                idxs: rest,
            });
        }
        works.push(RuleWork {
            node_id: node.id.clone(),
            label: node.label.clone(),
            rule_ids: node.rule_ids.clone(),
            members,
            hints,
            chunks: Vec::new(),
            chunk_ids: Vec::new(),
            summary_id: String::new(),
        });
    }
    works
}

// ── The requests ───────────────────────────────────────────────────────────────────────────

/// What the prompts need to know about the run.
struct PromptContext<'a> {
    repo_shape: &'a str,
    repo: String,
    model: &'a str,
    nonce: crate::prompt_frame::FrameNonce,
    system: String,
    rule_system: String,
    rules: HashMap<String, &'a str>,
}

/// The stage 1 and review-flag facts about one member, as one line of the member list.
pub(super) fn member_line(f: &Finding, idx: usize, with_repo: bool) -> String {
    let stage1 = stage1_of(f);
    let real = stage1.as_ref().map_or("not rated", |s| s.real.as_str());
    let reason: String = stage1
        .as_ref()
        .map(|s| s.reason.chars().take(REASON_CHARS).collect())
        .unwrap_or_default();
    let mut flags: Vec<String> = crate::review_flags::flags_of(f);
    if f.captures
        .contains_key(crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE)
    {
        flags.push("evidence_unverified".to_string());
    }
    for r in outlier_reasons_of(f) {
        flags.push(r.as_str().to_string());
    }
    let place = if with_repo {
        format!("{}:{}:{}", f.repo, f.path, f.line)
    } else {
        format!("{}:{}", f.path, f.line)
    };
    // A rule's declared minimum can raise the shown severity above what the per-site reviewer
    // rated; say so, so the group reviewer never reads the minimum as that reviewer's call.
    let severity = match stage1.as_ref().and_then(|s| s.severity.as_deref()) {
        Some(rated) if !rated.eq_ignore_ascii_case(&f.severity) => {
            format!(
                "{} (floor after review; per-site reviewer: {rated})",
                f.severity
            )
        }
        _ => f.severity.clone(),
    };
    let mut line = format!(
        "{idx}: {place} | {severity} | real: {real} | effort: {} | stage 1: {} | {}",
        f.effort.as_deref().unwrap_or("-"),
        reason.split_whitespace().collect::<Vec<_>>().join(" "),
        finding_headline(f),
    );
    if !flags.is_empty() {
        line.push_str(&format!(" | flags: {}", flags.join(", ")));
    }
    camerata_secrets::redact_str(&line).into_owned()
}

/// The lines every call of a run opens with: the repository and its shape. The same bytes lead
/// every chunk request and every rule summary request of the run, so the cached prefix
/// (the system prompt, then this) is read from the cache by every call after the first.
fn shared_prefix(ctx: &PromptContext<'_>) -> String {
    format!("Repository: {}\n{}\n", ctx.repo, ctx.repo_shape)
}

/// The user prompt for one chunk of a rule.
fn chunk_prompt(
    ctx: &PromptContext<'_>,
    work: &RuleWork,
    findings: &[Finding],
    chunk: &[usize],
    part: Option<(usize, usize)>,
) -> String {
    let with_repo = findings
        .iter()
        .map(|f| f.repo.as_str())
        .collect::<BTreeSet<_>>()
        .len()
        > 1;
    let mut p = shared_prefix(ctx);
    p.push_str(&format!("Rule group: {}\n", work.label));
    p.push_str(&format!("Rule group node: {}\n", work.node_id));
    if let Some((i, n)) = part {
        p.push_str(&format!(
            "Part {i} of {n} of this rule group. Place only the sites listed below; the other \
             parts are read in their own calls.\n"
        ));
    }
    p.push_str(&format!(
        "Rules in this group: {}\n",
        work.rule_ids.join(", ")
    ));
    for id in &work.rule_ids {
        if let Some(text) = ctx.rules.get(&id.to_ascii_uppercase()) {
            p.push_str(&format!("\nRule {id}: {text}\n"));
        }
    }
    p.push_str(
        "\nThe sites. Each line: index, place, severity, whether the per-site reviewer found it \
         real, effort, its one-line reason, the finding's headline, and any flags the report \
         raised on it.\n",
    );
    let lines: String = chunk
        .iter()
        .map(|&idx| {
            let m = &work.members[idx];
            member_line(&findings[m.row], idx, with_repo)
        })
        .collect::<Vec<_>>()
        .join("\n");
    p.push_str(&crate::prompt_frame::frame_untrusted(
        &ctx.nonce,
        &format!("sites of {}", work.node_id),
        &lines,
    ));
    p.push_str(
        "\nHint sub-groups (sites that simple shared-cause tests grouped; you may regroup):\n",
    );
    let in_chunk: BTreeSet<usize> = chunk.iter().copied().collect();
    let mut any = false;
    for h in &work.hints {
        let idxs: Vec<String> = h
            .idxs
            .iter()
            .filter(|i| in_chunk.contains(i))
            .map(ToString::to_string)
            .collect();
        if idxs.is_empty() {
            continue;
        }
        any = true;
        match &h.cause {
            Some(cause) => p.push_str(&format!("- {} ({cause}): {}\n", h.label, idxs.join(", "))),
            None => p.push_str(&format!("- {}: {}\n", h.label, idxs.join(", "))),
        }
    }
    if !any {
        p.push_str("- none\n");
    }
    p
}

/// The request for one chunk.
fn chunk_request(
    ctx: &PromptContext<'_>,
    work: &RuleWork,
    findings: &[Finding],
    chunk: &[usize],
    part: Option<(usize, usize)>,
) -> LlmRequest {
    with_stage_effort(
        LlmRequest::new(chunk_prompt(ctx, work, findings, chunk, part))
            .with_cache_breakpoints([shared_prefix(ctx).len()])
            .with_system(ctx.system.clone())
            .with_max_tokens(staged_max_tokens(
                chunk.len(),
                OUTPUT_TOKENS_PER_MEMBER,
                run_stage_effort(camerata_api_types::limits::InspectionStage::GroupReview),
            ))
            .with_temperature(AUDIT_TEMPERATURE)
            .with_response_schema(reply_schemas::stage2_reply_schema())
            .with_model(stage_model(Some(ctx.model))),
        Stage::GroupReview,
    )
}

/// A short digest of `parts`, for the ids of the calls.
fn content_digest<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let key = crate::checkpoint::batch_key("g", parts.into_iter());
    key.split_once(':')
        .map_or(key.clone(), |(_, d)| d.to_string())
}

/// Plan the chunks of every rule and build their requests. A chunk whose request does not
/// fit the model's window is split in halves until it does (A7); one that does not fit even with
/// a single member is left whole, so the runner records it as a failed part instead of sending it.
fn plan_chunks(
    ctx: &PromptContext<'_>,
    works: &mut [RuleWork],
    findings: &[Finding],
) -> Vec<(String, usize, Vec<usize>, LlmRequest)> {
    let mut out = Vec::new();
    for (wi, work) in works.iter_mut().enumerate() {
        let hints: Vec<Vec<usize>> = work.hints.iter().map(|h| h.idxs.clone()).collect();
        let mut pending: Vec<Vec<usize>> = chunk_plan(&hints, MAX_CHUNK_MEMBERS);
        pending.reverse();
        let mut final_chunks: Vec<Vec<usize>> = Vec::new();
        while let Some(chunk) = pending.pop() {
            let fits = |c: &[usize]| {
                request_budget::ensure_request_fits(&chunk_request(ctx, work, findings, c, None))
                    .is_ok()
            };
            if chunk.len() > 1 && !fits(&chunk) && fits(&chunk[..1]) {
                let mid = chunk.len() / 2;
                pending.push(chunk[mid..].to_vec());
                pending.push(chunk[..mid].to_vec());
            } else {
                final_chunks.push(chunk);
            }
        }
        let n = final_chunks.len();
        let mut ids = Vec::new();
        for (ci, chunk) in final_chunks.iter().enumerate() {
            let part = (n > 1).then_some((ci + 1, n));
            let req = chunk_request(ctx, work, findings, chunk, part);
            // The id names the content: the prompt without the run's delimiter token, which
            // differs from one attempt to the next whenever any row of the report does.
            let stable = req.prompt.replace(ctx.nonce.as_str(), "");
            let id = format!(
                "{}#{ci}@{}",
                work.node_id,
                content_digest([stable.as_str()])
            );
            ids.push(id.clone());
            out.push((id, wi, chunk.clone(), req));
        }
        work.summary_id = format!(
            "{}@{}",
            work.node_id,
            content_digest(ids.iter().map(String::as_str))
        );
        work.chunk_ids = ids;
        work.chunks = final_chunks;
    }
    out
}

// ── The stage's items ──────────────────────────────────────────────────────────────────────

/// The form of a group reply, as the system prompt states it.
const GROUP_FORM: &str = "{\"summary\": \"...\",\n \
    \"subgroups\": [{\"label\": \"...\", \"cause\": \"...\", \"summary\": \"...\", \"why_business\": \"...\", \"why_technical\": \"...\", \"members\": [index, ...]}],\n \
    \"outliers\": [{\"index\": i, \"reason\": \"<outlier reason>\", \"why\": \"...\"}],\n \
    \"escalations\": [{\"index\": i, \"reason\": \"<escalation reason>\", \"rank\": n, \"why\": \"...\"}],\n \
    \"disagreements\": [{\"index\": i, \"field\": \"severity\" or \"real\", \"stage1\": \"...\", \"mine\": \"...\", \"why\": \"...\"}]}\n\
    Every sub-group has `members`, the list of the index numbers of its sites, also when it holds \
    one site. A list with nothing in it is written as []. Every reason is taken from the closed \
    lists.";

/// The form of a rule-level summary reply.
const SUMMARY_FORM: &str = "{\"summary\": \"...\"}";

/// The retry of a request: the same request with the refusal and the form appended, and twice the
/// output room when the reply was cut off.
fn retried(
    req: &LlmRequest,
    form: &str,
    reject: &ItemReject,
    truncated: bool,
) -> Option<LlmRequest> {
    let note = format!(
        "\n\nYour previous reply was refused: {}. Answer again with one JSON object and nothing \
         else, with exactly the fields of this form:\n{form}\n",
        reject.reason
    );
    noted(req, &note, truncated)
}

/// The last try: a fresh conversation about the first request, which knows nothing of the replies
/// that were refused and is told to check the form before it answers. (The same request word for
/// word would be answered from the run's store with the reply that was refused.)
fn last_try_of(req: &LlmRequest, form: &str, more_room: bool) -> Option<LlmRequest> {
    let note = format!(
        "\n\nBefore you answer, check your reply against this form. It is one JSON object and \
         nothing else, with exactly these fields, none left out and none added:\n{form}\n"
    );
    noted(req, &note, more_room)
}

/// `req` with `note` at its end, and twice the output room with `more_room`.
fn noted(req: &LlmRequest, note: &str, more_room: bool) -> Option<LlmRequest> {
    let mut again = req.clone();
    again.prompt.push_str(note);
    if more_room {
        let raised = again
            .max_tokens
            .saturating_mul(2)
            .min(camerata_ui_core::scan::AGGREGATE_MAX_TOKENS_CEILING);
        if raised <= again.max_tokens {
            return None;
        }
        again.max_tokens = raised;
    }
    request_budget::ensure_request_fits(&again).ok()?;
    Some(again)
}

/// The chunk calls of a group review, in the shape the shared runner takes.
struct ChunkItems {
    requests: BTreeMap<String, LlmRequest>,
    order: Vec<String>,
    replies: BTreeMap<String, Stage2Reply>,
    /// The replies turned down so far for each call: whether each was cut off.
    refused: BTreeMap<String, Vec<bool>>,
}

impl StageItems for ChunkItems {
    type Id = String;

    fn items(&self) -> Vec<(String, LlmRequest)> {
        self.order
            .iter()
            .map(|id| (id.clone(), self.requests[id].clone()))
            .collect()
    }

    fn absorb(&mut self, id: &String, resp: LlmResponse) -> Result<(), ItemReject> {
        // A first reply that is not whole is asked again, because a whole one is worth more. From
        // the second on, what can be read counts.
        let tries = self.refused.entry(id.clone()).or_default();
        let read = if tries.is_empty() {
            Stage2Reply::parse(&resp.text)
        } else {
            Stage2Reply::parse_in_part(&resp.text)
        };
        match read {
            Ok(reply) => {
                self.replies.insert(id.clone(), reply);
                Ok(())
            }
            Err(why) => {
                tries.push(resp.truncated);
                Err(ItemReject::new(if resp.truncated {
                    "the reply was cut off at the output limit before it was complete".to_string()
                } else {
                    why
                }))
            }
        }
    }

    fn absorb_stored(&mut self, id: &String, resp: LlmResponse) -> Result<(), ItemReject> {
        let reply = Stage2Reply::parse_in_part(&resp.text).map_err(ItemReject::new)?;
        self.replies.insert(id.clone(), reply);
        Ok(())
    }

    fn retry(&self, id: &String, reject: &ItemReject) -> Option<LlmRequest> {
        let cut_off = self.refused.get(id).and_then(|t| t.last()) == Some(&true);
        retried(self.requests.get(id)?, GROUP_FORM, reject, cut_off)
    }

    // Not after a retry that was cut off with twice the room: the same again would be cut off too.
    fn last_try(&self, id: &String, _reject: &ItemReject) -> Option<LlmRequest> {
        let tries = self.refused.get(id)?;
        if tries.last() == Some(&true) {
            return None;
        }
        last_try_of(self.requests.get(id)?, GROUP_FORM, tries.contains(&true))
    }
}

/// The rule-level summary calls: one per rule that was read in more than one chunk.
struct SummaryItems {
    requests: BTreeMap<String, LlmRequest>,
    summaries: BTreeMap<String, String>,
}

impl StageItems for SummaryItems {
    type Id = String;

    fn items(&self) -> Vec<(String, LlmRequest)> {
        self.requests
            .iter()
            .map(|(id, req)| (id.clone(), req.clone()))
            .collect()
    }

    fn absorb(&mut self, id: &String, resp: LlmResponse) -> Result<(), ItemReject> {
        match parse_rule_summary(&resp.text) {
            Ok(summary) => {
                self.summaries.insert(id.clone(), summary);
                Ok(())
            }
            Err(why) => Err(ItemReject::new(why)),
        }
    }

    fn retry(&self, id: &String, reject: &ItemReject) -> Option<LlmRequest> {
        retried(self.requests.get(id)?, SUMMARY_FORM, reject, false)
    }

    fn last_try(&self, id: &String, _reject: &ItemReject) -> Option<LlmRequest> {
        last_try_of(self.requests.get(id)?, SUMMARY_FORM, false)
    }
}

// ── Applying a reply ───────────────────────────────────────────────────────────────────────

/// The severity labels in order, for the distance between two of them.
fn severity_notches(a: &str, b: &str) -> usize {
    let (a, b) = (severity_rank(a), severity_rank(b));
    usize::from(a.abs_diff(b))
}

/// The most places a flag or a note names.
const PLACES_NAMED: usize = 5;

/// The places that what was left out of the replies is about (`src/a.rs:14, src/b.rs:3 and 2
/// others`), as far as it says so and the call was asked about them. Empty when none is known.
fn places_left_out(work: &RuleWork, chunks: &[ChunkReply<'_>]) -> String {
    let (mut sites, mut others) = (BTreeSet::new(), 0);
    for (idxs, reply) in chunks.iter().filter_map(|c| Some((c.idxs, c.reply?))) {
        for site in &reply.sites_left_out {
            match site.filter(|i| idxs.contains(i)) {
                Some(i) => {
                    sites.insert(i);
                }
                None => others += 1,
            }
        }
    }
    let places: Vec<String> = sites
        .iter()
        .take(PLACES_NAMED)
        .map(|&i| {
            let m = &work.members[i];
            match m.line {
                0 => m.path.clone(),
                line => format!("{}:{line}", m.path),
            }
        })
        .collect();
    others += sites.len() - places.len();
    let places = places.join(", ");
    match (places.as_str(), others) {
        ("", _) | (_, 0) => places,
        (_, 1) => format!("{places} and 1 other"),
        (_, n) => format!("{places} and {n} others"),
    }
}

/// The highest sub-group ordinal under `rule` in `tree`, so new sub-groups never reuse an id a
/// kept placement still names.
fn max_sub_ordinal(tree: &ReviewTree, rule: &str) -> u32 {
    tree.nodes
        .iter()
        .filter(|n| n.level == NodeLevel::Subgroup && n.parent.as_deref() == Some(rule))
        .filter_map(|n| n.id.rsplit('/').next()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
}

/// The id of a rule's `unplaced` sub-group.
pub fn unplaced_sub_id(rule_node_id: &str) -> String {
    format!(
        "sub:{}/unplaced",
        rule_node_id.strip_prefix("rule:").unwrap_or(rule_node_id)
    )
}

/// The label of every rule's `unplaced` sub-group.
pub(crate) const UNPLACED_LABEL: &str = "Not placed by the group reviewer";
/// Its cause.
pub(crate) const UNPLACED_CAUSE: &str =
    "the group reviewer's rule groups did not name these sites, so they are kept together here";

/// What applying one rule's replies changed.
#[derive(Debug, Default)]
struct RuleApplied {
    unplaced: Vec<String>,
    stray_indexes: usize,
    /// Site keys whose escalation came back without a `rank`.
    ranks_defaulted: Vec<String>,
    /// How many sites kept the placement the grouping gave them, because a sub-group of a reply
    /// could not be read.
    kept: usize,
}

/// One chunk's reply, with the indexes the chunk was asked about.
struct ChunkReply<'a> {
    idxs: &'a [usize],
    reply: Option<&'a Stage2Reply>,
}

/// Write the replies of one rule onto the rows and into `tree` (the tree the final
/// `build_tree` starts from). Members of a chunk with no reply keep the place they had.
fn apply_rule(
    work: &RuleWork,
    chunks: &[ChunkReply<'_>],
    rule_summary: Option<String>,
    findings: &mut [Finding],
    tree: &mut ReviewTree,
) -> RuleApplied {
    let mut applied = RuleApplied::default();
    let rule_id = work.node_id.as_str();

    // Sub-groups: first placement of an index wins, an index the chunk was not asked about is
    // counted and ignored, and an index the reply leaves out is unplaced.
    struct NewSub {
        label: String,
        cause: String,
        summary: String,
        why_business: String,
        why_technical: String,
        idxs: Vec<usize>,
    }
    let mut new_subs: Vec<NewSub> = Vec::new();
    let mut placed: BTreeSet<usize> = BTreeSet::new();
    let mut unplaced: Vec<usize> = Vec::new();
    // Sites a sub-group that could not be read may have named: they stay where they are.
    let mut kept: Vec<usize> = Vec::new();
    let mut reviewed: BTreeSet<usize> = BTreeSet::new();
    for chunk in chunks {
        let Some(reply) = chunk.reply else { continue };
        let asked: BTreeSet<usize> = chunk.idxs.iter().copied().collect();
        reviewed.extend(asked.iter().copied());
        for sg in &reply.subgroups {
            let mut idxs = Vec::new();
            for &i in &sg.members {
                if !asked.contains(&i) {
                    applied.stray_indexes += 1;
                } else if placed.insert(i) {
                    idxs.push(i);
                }
            }
            if !idxs.is_empty() {
                new_subs.push(NewSub {
                    label: sg.label.clone(),
                    cause: sg.cause.clone(),
                    summary: sg.summary.clone(),
                    why_business: sg.why_business.clone(),
                    why_technical: sg.why_technical.clone(),
                    idxs,
                });
            }
        }
        for &i in chunk.idxs {
            if placed.contains(&i) {
                continue;
            }
            if reply.subgroups_left_out.is_empty() {
                unplaced.push(i);
            } else {
                kept.push(i);
            }
        }
    }
    if reviewed.is_empty() {
        return applied;
    }

    // The place of every reviewed member.
    let base = max_sub_ordinal(tree, rule_id);
    let mut sub_of: HashMap<usize, String> = HashMap::new();
    let mut new_nodes: Vec<TreeNode> = Vec::new();
    let mut label_cause_of: HashMap<usize, (String, String)> = HashMap::new();
    // A sub-group whose summary the architect edited keeps its node (and so the edit) when the
    // new sub-group has exactly its members; an edit never vanishes silently (A15).
    let edited: Vec<(BTreeSet<&str>, &TreeNode)> = tree
        .nodes
        .iter()
        .filter(|n| {
            n.level == NodeLevel::Subgroup
                && n.parent.as_deref() == Some(rule_id)
                && n.summary_source == TextSource::Reviewer
                && !n.members.is_empty()
        })
        .map(|n| (n.members.iter().map(String::as_str).collect(), n))
        .collect();
    let mut sub_members: HashMap<String, Vec<usize>> = HashMap::new();
    let mut kept_edits: HashMap<String, (String, TextSource)> = HashMap::new();
    for (n, sg) in new_subs.iter().enumerate() {
        let keys: BTreeSet<&str> = sg
            .idxs
            .iter()
            .map(|&i| work.members[i].key.as_str())
            .collect();
        let reused = edited.iter().find(|(members, _)| *members == keys);
        let id = match reused {
            Some((_, old)) => {
                kept_edits.insert(
                    old.id.clone(),
                    (old.summary.clone().unwrap_or_default(), old.summary_source),
                );
                old.id.clone()
            }
            None => crate::review_tree::sub_id(rule_id, base + 1 + n as u32),
        };
        for &i in &sg.idxs {
            sub_of.insert(i, id.clone());
            label_cause_of.insert(i, (sg.label.clone(), sg.cause.clone()));
        }
        sub_members.insert(id.clone(), sg.idxs.clone());
        let mut node = sub_node(&id, rule_id, &sg.label, &sg.cause);
        node.summary = Some(sg.summary.clone());
        node.why_business = Some(sg.why_business.clone()).filter(|t| !t.is_empty());
        node.why_technical = Some(sg.why_technical.clone()).filter(|t| !t.is_empty());
        if let Some((text, source)) = kept_edits.get(&id) {
            node.summary = Some(text.clone());
            node.summary_source = *source;
        }
        new_nodes.push(node);
    }
    if !unplaced.is_empty() {
        let id = unplaced_sub_id(rule_id);
        for &i in &unplaced {
            sub_of.insert(i, id.clone());
            label_cause_of.insert(i, (UNPLACED_LABEL.to_string(), UNPLACED_CAUSE.to_string()));
            applied.unplaced.push(work.members[i].key.clone());
        }
        if !new_nodes.iter().any(|n| n.id == id) {
            new_nodes.push(sub_node(&id, rule_id, UNPLACED_LABEL, UNPLACED_CAUSE));
        }
    }
    applied.kept = kept.len();
    for i in kept {
        let f = &findings[work.members[i].row];
        if let [_, _, sub] = f.group_path.as_slice() {
            sub_of.insert(i, sub.clone());
        }
        label_cause_of.insert(
            i,
            (
                f.review.subgroup_label.clone(),
                f.review.subgroup_cause.clone(),
            ),
        );
    }
    let reviewed_keys: BTreeSet<&str> = reviewed
        .iter()
        .map(|&i| work.members[i].key.as_str())
        .collect();
    for &i in &reviewed {
        let row = work.members[i].row;
        let f = &mut findings[row];
        if let Some(id) = sub_of.get(&i) {
            if f.group_path.len() == 3 {
                f.group_path[2].clone_from(id);
            }
        }
        // The columns this stage owns are rewritten from this reply alone.
        let (label, cause) = label_cause_of.get(&i).cloned().unwrap_or_default();
        f.review.subgroup_label = label;
        f.review.subgroup_cause = cause;
        f.review.outlier_reason = None;
        f.review.outlier_why.clear();
        f.review.stage2_disagreement.clear();
    }

    // What the model said about single sites.
    let mut outliers_by_sub: BTreeMap<String, Vec<Outlier>> = BTreeMap::new();
    let mut escalations: Vec<NodeEscalation> = Vec::new();
    let mut seen_outlier: BTreeSet<usize> = BTreeSet::new();
    for chunk in chunks {
        let Some(reply) = chunk.reply else { continue };
        let asked: BTreeSet<usize> = chunk.idxs.iter().copied().collect();
        for o in &reply.outliers {
            if !asked.contains(&o.index) {
                applied.stray_indexes += 1;
                continue;
            }
            if !seen_outlier.insert(o.index) {
                continue;
            }
            let m = &work.members[o.index];
            let f = &mut findings[m.row];
            f.review.outlier_reason = Some(o.reason);
            f.review.outlier_why.clone_from(&o.why);
            if let Some(sub) = sub_of.get(&o.index) {
                outliers_by_sub
                    .entry(sub.clone())
                    .or_default()
                    .push(Outlier {
                        key: m.key.clone(),
                        reason: o.reason,
                        by: OutlierBy::Model,
                        why: o.why.clone(),
                    });
            }
        }
        let mut seen_escalation: BTreeSet<usize> = BTreeSet::new();
        for e in &reply.escalations {
            if !asked.contains(&e.index) {
                applied.stray_indexes += 1;
                continue;
            }
            if e.rank_defaulted {
                let key = work.members[e.index].key.clone();
                if !applied.ranks_defaulted.contains(&key) {
                    applied.ranks_defaulted.push(key);
                }
            }
            // One reason per site: the highest-ranked one the reply gave. Rank 0 (none given)
            // sorts after every ranked one, as the tree does.
            let order = |reason: EscalationReason, rank: u32| {
                (reason.rank(), if rank == 0 { u32::MAX } else { rank })
            };
            if !seen_escalation.insert(e.index) {
                if let Some(have) = escalations
                    .iter_mut()
                    .find(|x| x.key == work.members[e.index].key)
                {
                    if order(e.reason, e.rank) < order(have.reason, have.rank) {
                        have.reason = e.reason;
                        have.rank = e.rank;
                        have.why.clone_from(&e.why);
                    }
                }
                continue;
            }
            escalations.push(NodeEscalation {
                key: work.members[e.index].key.clone(),
                reason: e.reason,
                rank: e.rank,
                why: e.why.clone(),
            });
        }
        let mut seen_field: BTreeSet<(usize, &'static str)> = BTreeSet::new();
        for d in &reply.disagreements {
            if !asked.contains(&d.index) {
                applied.stray_indexes += 1;
                continue;
            }
            if !seen_field.insert((d.index, d.field.as_str())) {
                continue;
            }
            let m = &work.members[d.index];
            let f = &mut findings[m.row];
            // Stage 1's own value, read from the row, whatever the reply quotes.
            let stage1_value = match d.field {
                // Stage 1's own rating, not the severity a severity floor raised it to; a run
                // saved before that was kept falls back to the row's severity.
                DisagreementField::Severity => stage1_of(f)
                    .and_then(|s| s.severity)
                    .unwrap_or_else(|| f.severity.clone()),
                DisagreementField::Real => stage1_of(f)
                    .map(|s| s.real.as_str().to_string())
                    .unwrap_or_default(),
            };
            let conflicts = match d.field {
                DisagreementField::Severity => severity_notches(&stage1_value, &d.mine) >= 2,
                DisagreementField::Real => !stage1_value.is_empty() && stage1_value != d.mine,
            };
            let differs = stage1_value != d.mine;
            if !differs {
                continue;
            }
            f.review
                .stage2_disagreement
                .push(camerata_api_types::review::Stage2Disagreement {
                    field: d.field,
                    stage1: stage1_value,
                    mine: d.mine.clone(),
                    why: d.why.clone(),
                });
            if conflicts {
                let key = m.key.clone();
                match escalations.iter_mut().find(|x| x.key == key) {
                    Some(have)
                        if have.reason.rank() <= EscalationReason::ConflictingVerdicts.rank() => {}
                    Some(have) => {
                        have.reason = EscalationReason::ConflictingVerdicts;
                        have.why.clone_from(&d.why);
                    }
                    None => escalations.push(NodeEscalation {
                        key,
                        reason: EscalationReason::ConflictingVerdicts,
                        rank: 0,
                        why: d.why.clone(),
                    }),
                }
            }
        }
    }

    // The tree the final build starts from: new sub-groups with their model outliers, the rule's
    // escalations and summary.
    for node in tree
        .nodes
        .iter_mut()
        .filter(|n| n.level == NodeLevel::Subgroup && n.parent.as_deref() == Some(rule_id))
    {
        node.outliers
            .retain(|o| !(o.by == OutlierBy::Model && reviewed_keys.contains(o.key.as_str())));
    }
    for mut node in new_nodes {
        if let Some(outliers) = outliers_by_sub.remove(&node.id) {
            node.outliers = outliers;
        }
        // A9, per sub-group: its summary against the sub-group's own data. An edited summary is
        // the architect's and is not checked.
        if node.summary_source != TextSource::Reviewer {
            if let (Some(text), Some(idxs)) = (&node.summary, sub_members.get(&node.id)) {
                node.flags =
                    sub_summary_flags(text, work, idxs, &node.outliers, &escalations, findings);
            }
        }
        match tree.nodes.iter_mut().find(|n| n.id == node.id) {
            Some(existing) => *existing = node,
            None => tree.nodes.push(node),
        }
    }
    // What is left is about sites that kept their sub-group.
    for (id, outliers) in outliers_by_sub {
        if let Some(node) = tree.nodes.iter_mut().find(|n| n.id == id) {
            node.outliers.extend(outliers);
        }
    }
    let summary = match chunks.iter().filter_map(|c| c.reply).count() {
        0 => None,
        _ => Some(rule_summary.unwrap_or_else(|| {
            chunks
                .iter()
                .filter_map(|c| c.reply)
                .map(|r| r.summary.trim())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        })),
    };
    let escalation_count = escalations.len();
    if let Some(rule) = tree.nodes.iter_mut().find(|n| n.id == rule_id) {
        rule.escalations
            .retain(|e| !reviewed_keys.contains(e.key.as_str()));
        rule.escalations.extend(escalations);
        if let Some(summary) = &summary {
            // A summary the architect edited is his: a rerun does not overwrite it.
            if rule.summary_source != TextSource::Reviewer {
                rule.summary = Some(summary.clone());
                rule.summary_source = TextSource::Model;
            }
        }
    }

    // A9: the summary against the data.
    let flags = match tree.nodes.iter().find(|n| n.id == rule_id) {
        Some(rule) if rule.summary_source == TextSource::Reviewer => Vec::new(),
        Some(rule) => {
            let text = rule.summary.clone().unwrap_or_default();
            summary_flags(&text, work, findings, tree, &sub_of, escalation_count)
        }
        None => Vec::new(),
    };
    if let Some(rule) = tree.nodes.iter_mut().find(|n| n.id == rule_id) {
        if summary.is_some() {
            rule.flags = flags;
        }
    }
    applied
}

fn sub_node(id: &str, rule_id: &str, label: &str, cause: &str) -> TreeNode {
    TreeNode {
        id: id.to_string(),
        level: NodeLevel::Subgroup,
        parent: Some(rule_id.to_string()),
        label: label.to_string(),
        rule_ids: Vec::new(),
        kind: crate::review_tree::NodeKind::Bulk,
        cause: Some(cause.to_string()),
        members: Vec::new(),
        outliers: Vec::new(),
        summary: None,
        summary_source: TextSource::Model,
        why_business: None,
        why_technical: None,
        escalations: Vec::new(),
        flags: Vec::new(),
    }
}

/// The flags a sub-group's summary earns against its own members: a count it states that the
/// sub-group's data contradicts, and a member that differs in cause (a model outlier) that it does
/// not name.
fn sub_summary_flags(
    summary: &str,
    work: &RuleWork,
    idxs: &[usize],
    outliers: &[Outlier],
    escalations: &[NodeEscalation],
    findings: &[Finding],
) -> Vec<String> {
    let keys: BTreeSet<&str> = idxs.iter().map(|&i| work.members[i].key.as_str()).collect();
    let mut outlier_keys: BTreeSet<&str> = outliers.iter().map(|o| o.key.as_str()).collect();
    for &i in idxs {
        if !crate::review_tree::engine_outlier_reasons(&findings[work.members[i].row]).is_empty() {
            outlier_keys.insert(work.members[i].key.as_str());
        }
    }
    let by_cause: BTreeSet<&str> = outliers
        .iter()
        .filter(|o| o.reason.differs_in_cause())
        .map(|o| o.key.as_str())
        .collect();
    let facts = SummaryFacts {
        sites: idxs.len(),
        subgroup_sizes: vec![idxs.len()],
        outliers: outlier_keys.len(),
        escalations: escalations
            .iter()
            .filter(|e| keys.contains(e.key.as_str()))
            .count(),
        files: idxs
            .iter()
            .map(|&i| work.members[i].path.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        unplaced: 0,
        must_name: idxs
            .iter()
            .map(|&i| &work.members[i])
            .filter(|m| by_cause.contains(m.key.as_str()))
            .map(|m| (m.key.clone(), m.path.clone(), m.line, m.idx))
            .collect(),
    };
    check_summary(summary, &facts)
}

/// The flags a rule's summary earns against the final placement.
fn summary_flags(
    summary: &str,
    work: &RuleWork,
    findings: &[Finding],
    tree: &ReviewTree,
    sub_of: &HashMap<usize, String>,
    escalations: usize,
) -> Vec<String> {
    // Sub-group sizes: the new ones by index, and the kept ones by their rows' place.
    let mut size_of: BTreeMap<String, usize> = BTreeMap::new();
    for m in &work.members {
        let id = sub_of
            .get(&m.idx)
            .cloned()
            .or_else(|| findings[m.row].group_path.get(2).cloned())
            .unwrap_or_default();
        *size_of.entry(id).or_default() += 1;
    }
    let sub_ids: BTreeSet<&str> = size_of.keys().map(String::as_str).collect();
    let mut outlier_keys: BTreeSet<&str> = BTreeSet::new();
    let mut by_cause: BTreeSet<&str> = BTreeSet::new();
    for n in tree
        .nodes
        .iter()
        .filter(|n| sub_ids.contains(n.id.as_str()))
    {
        for o in &n.outliers {
            outlier_keys.insert(o.key.as_str());
            if o.reason.differs_in_cause() {
                by_cause.insert(o.key.as_str());
            }
        }
    }
    let unplaced_id = unplaced_sub_id(&work.node_id);
    let files: BTreeSet<&str> = work.members.iter().map(|m| m.path.as_str()).collect();
    let must_name: Vec<(String, String, usize, usize)> = work
        .members
        .iter()
        .filter(|m| {
            by_cause.contains(m.key.as_str())
                || sub_of.get(&m.idx).is_some_and(|s| *s == unplaced_id)
        })
        .map(|m| (m.key.clone(), m.path.clone(), m.line, m.idx))
        .collect();
    let facts = SummaryFacts {
        sites: work.members.len(),
        subgroup_sizes: size_of.values().copied().collect(),
        outliers: outlier_keys.len(),
        escalations,
        files: files.len(),
        unplaced: size_of.get(&unplaced_id).copied().unwrap_or(0),
        must_name,
    };
    check_summary(summary, &facts)
}

// ── The run ────────────────────────────────────────────────────────────────────────────────

/// What the group review needs besides the report.
#[derive(Clone)]
pub struct GroupReviewConfig<'a> {
    /// The resolved model ([`resolve_group_review_model`]).
    pub model: &'a str,
    /// One repo-shape sentence, e.g. "This is a Next.js repo with 42 code files."
    pub repo_shape: &'a str,
    /// `(rule id, directive)` for the rule text of each group.
    pub rules: &'a [(String, String)],
    /// The escalation settings. The counted lines are the report's own and replace the value
    /// given here.
    pub rank: RankSettings,
    /// The most calls in flight at once.
    pub max_in_flight: usize,
    /// The model runs through the Claude Code CLI (no tools, but it can drift into agent mode):
    /// the prompts say outright that no tools exist.
    pub cli_backend: bool,
    /// The run is a Message Batch run (the scan mode resolved to Batch): the stage's calls go
    /// out as provider batches when the model seam carries a batch API, at the batch price. Off
    /// for the CLI backend and for a run that must answer now (no job to record a batch id on).
    pub batch: bool,
    /// The job the stage reports to: its activity is touched and its progress set as calls end.
    pub job: Option<(&'a crate::jobs::JobStore, &'a str)>,
    /// Where the stage shows in Agent activity: the transcript store and the key the panel reads.
    pub feedback: Option<(&'a crate::transcript::TranscriptStore, &'a str)>,
}

/// What a group review run came to.
#[derive(Debug, Clone, Default)]
pub struct GroupReviewOutcome {
    /// Rules every call of which was read.
    pub rules_reviewed: usize,
    /// Rules with a call that could not be read (each is a failed part of the report).
    pub rules_failed: usize,
    /// The site keys no sub-group named; they sit in the rule's `unplaced` sub-group.
    pub unplaced: Vec<String>,
    /// Indexes a reply named that are not members of what it was asked about.
    pub stray_indexes: usize,
    /// The site keys whose escalation came back with no `rank`: they keep the engine's order and
    /// sort after every ranked escalation. Also recorded as an operator note in the ledger.
    pub ranks_defaulted: Vec<String>,
    /// One sentence for each rule a reply about which could be read only in part: what was left
    /// out and how many sites keep the placement the grouping gave them. Also recorded as
    /// operator notes in the ledger.
    pub read_in_part: Vec<String>,
    /// `(node id, bytes of the user prompt)` of every call planned, rule-level summary calls
    /// included.
    pub prompt_bytes: Vec<(String, usize)>,
}

/// The user prompt of a rule's summary call: the parts' summaries, the sub-groups they chose
/// (with their sizes) and the sites that do not share their sub-group's cause.
fn summary_prompt(
    ctx: &PromptContext<'_>,
    work: &RuleWork,
    chunk_summaries: &[String],
    chunks: &[ChunkReply<'_>],
) -> String {
    let mut p = shared_prefix(ctx);
    p.push_str(&format!("Rule group: {}\n", work.label));
    p.push_str(&format!("Rule group node: {}\n", work.node_id));
    p.push_str(&format!(
        "Rules in this group: {}\n",
        work.rule_ids.join(", ")
    ));
    p.push_str("\nThe summaries of the parts, in order:\n");
    let mut text = String::new();
    for (i, s) in chunk_summaries.iter().enumerate() {
        text.push_str(&format!("Part {}: {s}\n", i + 1));
    }
    p.push_str(&crate::prompt_frame::frame_untrusted(
        &ctx.nonce,
        &format!("part summaries of {}", work.node_id),
        &text,
    ));
    p.push_str("\nThe sub-groups the parts were sorted into:\n");
    let mut sizes = String::new();
    let mut outliers = String::new();
    for chunk in chunks {
        let Some(reply) = chunk.reply else { continue };
        let asked: BTreeSet<usize> = chunk.idxs.iter().copied().collect();
        for sg in &reply.subgroups {
            let n = sg.members.iter().filter(|i| asked.contains(i)).count();
            sizes.push_str(&format!("- {} ({n} sites): {}\n", sg.label, sg.cause));
        }
        for o in reply
            .outliers
            .iter()
            .filter(|o| o.reason.differs_in_cause() && asked.contains(&o.index))
        {
            let m = &work.members[o.index];
            outliers.push_str(&format!(
                "- {}:{} ({}): {}\n",
                m.path,
                m.line,
                o.reason.as_str(),
                o.why
            ));
        }
    }
    p.push_str(&crate::prompt_frame::frame_untrusted(
        &ctx.nonce,
        &format!("sub-groups of {}", work.node_id),
        &sizes,
    ));
    if !outliers.is_empty() {
        p.push_str(
            "\nSites that do not share their sub-group's cause. Name each in the summary:\n",
        );
        p.push_str(&crate::prompt_frame::frame_untrusted(
            &ctx.nonce,
            &format!("outliers of {}", work.node_id),
            &outliers,
        ));
    }
    p
}

/// Every text the group reviewer's prompts frame for `findings`: the path, detail and snippet, and
/// the whole site line (it adds the per-site reviewer's reason, the effort and the flags). The
/// run's frame token is drawn to occur in none of them.
pub(super) fn texts_to_frame(findings: &[Finding]) -> Vec<String> {
    findings
        .iter()
        .flat_map(|f| {
            [
                f.path.clone(),
                f.detail.clone(),
                f.snippet.clone(),
                member_line(f, 0, true),
            ]
        })
        .collect()
}

/// Run the group reviewer over `report`'s tree: one call per rule (more for a big one),
/// then the escalation formula over what they asked for. Writes the summaries, sub-groups,
/// outliers, escalation candidates and the rows' columns, records the stage and the escalation
/// block in the report's ledger, and lists every call that could not be read as a failed part.
/// Nothing is removed from the report.
pub async fn review_groups(
    report: &mut ScanReport,
    llm: &dyn LlmPort,
    cfg: &GroupReviewConfig<'_>,
    meter: Option<&UsageMeter>,
) -> GroupReviewOutcome {
    let mut outcome = GroupReviewOutcome::default();
    // The tree is made from the rows (this is idempotent) so the rules are the report's own.
    report.assign_site_keys();
    let mut works = build_works(report);
    let sites = report.findings.len();
    if works.is_empty() {
        record_ledger(report, cfg, &outcome, sites);
        return outcome;
    }

    // One delimiter token for every call of the run, drawn so it occurs in no text it frames.
    let texts = texts_to_frame(&report.findings);
    let avoid: Vec<&str> = texts.iter().map(String::as_str).collect();
    let nonce = crate::prompt_frame::FrameNonce::generate_avoiding(&avoid);
    let repo_label = report.repos.join(", ");
    let ctx = PromptContext {
        repo_shape: cfg.repo_shape,
        repo: repo_label.clone(),
        model: cfg.model,
        system: crate::prompt_frame::with_untrusted_clause(
            group_review_system_prompt_for(cfg.cli_backend),
            &nonce,
        ),
        rule_system: crate::prompt_frame::with_untrusted_clause(
            rule_summary_system_prompt_for(cfg.cli_backend),
            &nonce,
        ),
        nonce,
        rules: cfg
            .rules
            .iter()
            .map(|(id, text)| (id.to_ascii_uppercase(), text.as_str()))
            .collect(),
    };

    // Pass A: one call per chunk of every rule.
    let planned = plan_chunks(&ctx, &mut works, &report.findings);
    let mut chunk_of: BTreeMap<String, (usize, Vec<usize>)> = BTreeMap::new();
    let mut items = ChunkItems {
        requests: BTreeMap::new(),
        order: Vec::new(),
        replies: BTreeMap::new(),
        refused: BTreeMap::new(),
    };
    for (id, wi, idxs, req) in planned {
        outcome
            .prompt_bytes
            .push((works[wi].node_id.clone(), req.prompt.len()));
        chunk_of.insert(id.clone(), (wi, idxs));
        items.order.push(id.clone());
        items.requests.insert(id, req);
    }
    // With the run's checkpoint folder in scope, every call that is read is written down as it
    // ends, so a restarted run re-asks only the chunks with no result and reports the usage of
    // the ones it skips (design 6.2). The rule-level summary calls have a checkpoint of their own.
    let chunk_checkpoint = crate::checkpoint::stage_checkpoint("group-review");
    let summary_checkpoint = crate::checkpoint::stage_checkpoint("group-review-summary");
    // A Message Batch when the run is a batch run on the API backend and the seam carries a
    // batch API; real time otherwise (the CLI backend has no batches).
    let (mode, batch_api) =
        stage_batch::mode_and_api(llm, cfg.batch && !cfg.cli_backend, cfg.max_in_flight);
    let stage_ctx = StageCtx {
        repo: &repo_label,
        model: cfg.model,
        realtime: llm,
        batch: batch_api,
        meter,
        job: cfg.job,
        checkpoint: chunk_checkpoint.as_ref(),
        settings: StageSettings::default(),
        feedback: cfg.feedback.map(|(store, key)| StageFeedback {
            store,
            key,
            name: "Group review",
        }),
    };
    let ran = run_stage(Stage::GroupReview, &mut items, mode, &stage_ctx).await;
    // A lone sub-group that left `members` out holds every index of its part.
    for (id, reply) in items.replies.iter_mut() {
        if let Some((_, idxs)) = chunk_of.get(id) {
            reply.fill_omitted_members(idxs);
        }
    }

    // What came back, per rule.
    let mut failed_reasons: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut failed_items: BTreeMap<usize, Vec<&super::stage_batch::FailedItem<String>>> =
        BTreeMap::new();
    for f in &ran.failed {
        if let Some((wi, _)) = chunk_of.get(&f.id) {
            failed_reasons
                .entry(*wi)
                .or_default()
                .push(f.reason.clone());
            failed_items.entry(*wi).or_default().push(f);
        }
    }
    if let Some(cancelled) = &ran.cancelled {
        for id in &cancelled.not_sent {
            if let Some((wi, _)) = chunk_of.get(id) {
                failed_reasons
                    .entry(*wi)
                    .or_default()
                    .push("the job was cancelled before this part was read".to_string());
            }
        }
    }

    // Pass B: the rule-level summary of a rule read in more than one chunk, once every one
    // of its chunks has been read.
    let mut summaries = SummaryItems {
        requests: BTreeMap::new(),
        summaries: BTreeMap::new(),
    };
    for work in &works {
        let wi = works
            .iter()
            .position(|w| w.node_id == work.node_id)
            .unwrap_or(0);
        if work.chunks.len() < 2 || failed_reasons.contains_key(&wi) {
            continue;
        }
        let chunk_replies: Vec<ChunkReply<'_>> = work
            .chunks
            .iter()
            .enumerate()
            .map(|(ci, idxs)| ChunkReply {
                idxs,
                reply: work.chunk_ids.get(ci).and_then(|id| items.replies.get(id)),
            })
            .collect();
        let chunk_summaries: Vec<String> = chunk_replies
            .iter()
            .filter_map(|c| c.reply.map(|r| r.summary.clone()))
            .collect();
        if chunk_summaries.len() != work.chunks.len() {
            continue;
        }
        let req = with_stage_effort(
            LlmRequest::new(summary_prompt(&ctx, work, &chunk_summaries, &chunk_replies))
                .with_cache_breakpoints([shared_prefix(&ctx).len()])
                .with_system(ctx.rule_system.clone())
                .with_max_tokens(staged_max_tokens(
                    1,
                    2_000,
                    run_stage_effort(camerata_api_types::limits::InspectionStage::GroupReview),
                ))
                .with_temperature(AUDIT_TEMPERATURE)
                .with_response_schema(reply_schemas::rule_summary_reply_schema())
                .with_model(stage_model(Some(cfg.model))),
            Stage::GroupReview,
        );
        outcome
            .prompt_bytes
            .push((work.node_id.clone(), req.prompt.len()));
        summaries.requests.insert(work.summary_id.clone(), req);
    }
    let summary_ran = if summaries.requests.is_empty() {
        None
    } else {
        let summary_ctx = StageCtx {
            checkpoint: summary_checkpoint.as_ref(),
            settings: stage_ctx.settings.clone(),
            feedback: cfg.feedback.map(|(store, key)| StageFeedback {
                store,
                key,
                name: "Group review, rule summaries",
            }),
            ..stage_ctx
        };
        Some(run_stage(Stage::GroupReview, &mut summaries, mode, &summary_ctx).await)
    };

    // Apply every rule's replies to the rows and to the tree the final build starts from.
    let mut tree = report.tree.clone().unwrap_or_default();
    let mut prev_failed: Vec<(
        usize,
        String,
        FailureClass,
        Vec<camerata_llm::failure::AttemptRecord>,
    )> = Vec::new();
    for (wi, work) in works.iter().enumerate() {
        let chunk_replies: Vec<ChunkReply<'_>> = work
            .chunks
            .iter()
            .enumerate()
            .map(|(ci, idxs)| ChunkReply {
                idxs,
                reply: work.chunk_ids.get(ci).and_then(|id| items.replies.get(id)),
            })
            .collect();
        let rule_summary = summaries.summaries.get(&work.summary_id).cloned();
        let applied = apply_rule(
            work,
            &chunk_replies,
            rule_summary,
            &mut report.findings,
            &mut tree,
        );
        outcome.unplaced.extend(applied.unplaced);
        outcome.stray_indexes += applied.stray_indexes;
        outcome.ranks_defaulted.extend(applied.ranks_defaulted);
        let left_out: Vec<&str> = chunk_replies
            .iter()
            .filter_map(|c| c.reply)
            .flat_map(|r| {
                r.subgroups_left_out
                    .iter()
                    .chain(&r.outliers_left_out)
                    .chain(&r.reasons_left_out)
            })
            .map(String::as_str)
            .collect();
        if !left_out.is_empty() {
            // The reasons hold words of the reply: shortened, and no credential in them.
            let left_out = camerata_llm::failure::scrub_message(
                &left_out.join("; "),
                camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
            );
            let places = places_left_out(work, &chunk_replies);
            // And for the reviewer, at the rule.
            if let Some(rule) = tree.nodes.iter_mut().find(|n| n.id == work.node_id) {
                rule.flags.push(match places.as_str() {
                    "" => format!("read_in_part:{}", applied.kept),
                    _ => format!("read_in_part:{}:{places}", applied.kept),
                });
            }
            let about = match places.as_str() {
                "" => String::new(),
                _ => format!(". What was left out speaks of {places}"),
            };
            outcome.read_in_part.push(format!(
                "group review: the reply about the rule {} ({}) could be read only in part. What \
                 could not be read was left out ({}); {} of its {} site(s) keep the placement the \
                 grouping gave them{about}",
                work.label,
                work.node_id,
                left_out,
                applied.kept,
                work.members.len(),
            ));
        }
        if failed_reasons.contains_key(&wi) {
            outcome.rules_failed += 1;
        } else {
            outcome.rules_reviewed += 1;
        }
    }
    if let Some(ran) = &summary_ran {
        for f in &ran.failed {
            // The class the runner gave the failure (a credit stop stays a credit stop), as for
            // a failed chunk above, never a blanket Content.
            prev_failed.push((
                works.iter().position(|w| w.summary_id == f.id).unwrap_or(0),
                f.reason.clone(),
                f.class,
                f.attempts.clone(),
            ));
        }
    }

    // The failed parts, by name.
    for (wi, reasons) in &failed_reasons {
        let work = &works[*wi];
        let files: Vec<String> = {
            let mut v: Vec<String> = work.members.iter().map(|m| m.path.clone()).collect();
            v.sort();
            v.dedup();
            v
        };
        let attempts = failed_items
            .get(wi)
            .map(|items| items.iter().flat_map(|f| f.attempts.clone()).collect())
            .unwrap_or_default();
        let class = failed_items
            .get(wi)
            .and_then(|items| items.first())
            .map_or(FailureClass::Content, |f| f.class);
        report.failed_passes.push(FailedPass {
            repo: repo_label.clone(),
            pass: "group review".to_string(),
            reason: format!(
                "the group reviewer could not read the rule {} ({}), so its {} site{} keep the \
                 placement the grouping gave them and carry no summary or escalation from it: {}",
                work.label,
                work.node_id,
                work.members.len(),
                if work.members.len() == 1 { "" } else { "s" },
                reasons.join("; ")
            ),
            files_not_reviewed: 0,
            class,
            files,
            attempts,
            scope_note: false,
        });
    }
    for (wi, reason, class, attempts) in prev_failed {
        let work = &works[wi];
        report.failed_passes.push(FailedPass {
            repo: repo_label.clone(),
            pass: "group review".to_string(),
            reason: format!(
                "the rule-level summary of {} ({}) could not be written, so its summary is the \
                 parts' summaries as they were: {reason}",
                work.label, work.node_id
            ),
            files_not_reviewed: 0,
            class,
            files: Vec::new(),
            attempts,
            scope_note: false,
        });
    }

    // The final tree: every row in exactly one sub-group, nodes above them, then the line.
    let prev = Some(tree);
    let run_id = report.run_id.clone().unwrap_or_default();
    let mut rebuilt = crate::review_tree::build_tree(
        &mut report.findings,
        &mut report.discarded,
        prev.as_ref(),
        &crate::review_tree::ToolMap::builtin(),
        &run_id,
    );
    let mut settings = cfg.rank.clone();
    settings.counted_lines = report.code_lines;
    // The rows are read for a hold by themselves here: the rules the run is audited with are not
    // at this stage, and the line is marked again from them whenever the report is loaded or
    // exported ([`crate::report_export::re_mark_line`]).
    let ranked = rank_candidates_with(
        &rebuilt.nodes,
        &report.findings,
        &settings,
        Default::default(),
    );
    rebuilt.budget = ranked.budget;
    rebuilt.candidates = ranked.candidates;
    rebuilt.sync_rows(&mut report.findings);
    rebuilt.group_reviewed = outcome.rules_reviewed + outcome.rules_failed > 0;
    report.tree = Some(rebuilt);

    record_ledger(report, cfg, &outcome, sites);
    if !outcome.read_in_part.is_empty() {
        report
            .ledger
            .record_runner_notes(outcome.read_in_part.clone());
    }
    if !outcome.ranks_defaulted.is_empty() {
        // Never silent: the operator is told which escalations had no rank from the reviewer.
        report.ledger.record_runner_notes(vec![format!(
            "group review: {} escalation(s) came back without a rank and were kept, not refused. \
             They sort after every ranked escalation in the engine's order: {}",
            outcome.ranks_defaulted.len(),
            outcome.ranks_defaulted.join(", ")
        )]);
    }
    outcome
}

/// Record the stage (its model, and that it removed no site) and the escalation block.
fn record_ledger(
    report: &mut ScanReport,
    cfg: &GroupReviewConfig<'_>,
    outcome: &GroupReviewOutcome,
    sites: usize,
) {
    report
        .ledger
        .record_stage_sample(crate::scan_ledger::StageSample {
            stage: STAGE_SAMPLE_NAME.to_string(),
            rows_in: sites,
            rows_out: report.findings.len(),
            accounting: crate::scan_ledger::StageAccounting::default(),
            model: Some(cfg.model.to_string()),
        });
    let tree = report.tree.clone().unwrap_or_default();
    let mut by_reason: BTreeMap<String, usize> = BTreeMap::new();
    let mut over_by_reason: BTreeMap<String, usize> = BTreeMap::new();
    for c in tree.candidates.iter().filter(|c| c.escalated) {
        *by_reason.entry(c.reason.as_str().to_string()).or_default() += 1;
        if let Some(why) = c.over_budget_reason {
            *over_by_reason.entry(why.as_str().to_string()).or_default() += 1;
        }
    }
    let budget = tree.budget;
    let total = report.findings.len();
    report
        .ledger
        .record_escalation(crate::scan_ledger::EscalationBlock {
            model: Some(cfg.model.to_string()),
            rate_per_kloc: cfg.rank.rate_per_kloc,
            floor: cfg.rank.floor,
            counted_lines: report.code_lines,
            budget: budget.budget,
            // Both counts are in sites (slots), the unit the budget is in; the rows behind them
            // are stated beside, so the two units never mix in one subtraction.
            candidates: camerata_api_types::review::count_slots(tree.candidates.iter()).0,
            escalated: budget.escalated,
            candidate_rows: tree.candidates.len(),
            escalated_rows: tree.candidates.iter().filter(|c| c.escalated).count(),
            over_budget: budget.over_budget,
            total_sites: total,
            share_escalated: if total == 0 {
                0.0
            } else {
                budget.escalated as f64 / total as f64
            },
            by_reason,
            over_budget_by_reason: over_by_reason,
            over_budget_held: crate::scan_ledger::EscalationBlock::held_over_budget_rows(
                tree.candidates.iter(),
                &cfg.rank.over_budget_reasons,
            ),
            over_budget_reasons: cfg
                .rank
                .over_budget_reasons
                .iter()
                .map(|r| r.as_str().to_string())
                .collect(),
            over_budget_set_recorded: true,
            unplaced: outcome.unplaced.clone(),
            rules_reviewed: outcome.rules_reviewed,
            rules_failed: outcome.rules_failed,
        });
}

/// What the stage's meter learned about spend, folded into the scan's report: the spend limit's
/// record, an outage stop and the batch runner's notes.
pub(super) fn fold_spend_into_report(report: &mut ScanReport, meter: &UsageMeter) {
    // The batch runner's notes are kept whether or not a limit was set, and join the scan's.
    report.ledger.record_runner_notes(meter.notes());
    // The spend limit: what it stopped here is a failed part and joins the scan's record.
    if let Some(cap) = meter.cost_cap_record() {
        let has_new = !cap.not_run_passes.is_empty() || !cap.not_run_stages.is_empty();
        if has_new {
            report.failed_passes.extend(cap.failed_passes());
        }
        // Always folded: this meter counts the whole run (it continues the scan's, and a resumed
        // stage puts its stored usage on it), so the record's spend must be its total even when
        // the stage refused nothing, or the final report reads the scan's smaller figure beside a
        // run that is past its limit.
        match report.ledger.cost_cap().cloned() {
            Some(mut earlier) => {
                earlier.absorb(cap);
                report.ledger.record_cost_cap(earlier);
            }
            None => report.ledger.record_cost_cap(cap),
        }
    }
    // An outage that stopped this stage.
    if let Some(outage) = meter.outage_record() {
        report.failed_passes.extend(outage.failed_passes());
        if report.ledger.outage().is_none() {
            report.ledger.record_outage(outage);
        }
    }
}

/// The failed part a group reviewer that did not start leaves on `report`: named for the stage,
/// with the refusal's reason, and of the class of what held it back (the outage stop, the spend
/// limit, else the first part that failed), so the run's account reads it as a part that did not
/// run for that cause.
fn not_started_part(report: &ScanReport, why: &str) -> crate::ai_audit::FailedPass {
    use crate::ai_audit::FailureClass;
    let class = if report.ledger.is_outage_stopped() {
        FailureClass::OutageStop
    } else if report.ledger.is_cost_capped() {
        FailureClass::SpendLimit
    } else {
        report
            .failed_passes
            .iter()
            .find(|f| {
                !f.scope_note
                    && !f
                        .pass
                        .starts_with(crate::scan_ledger::INTEGRITY_PASS_PREFIX)
                    && !crate::onboard::is_redone_by_a_recheck(f)
            })
            .map_or(FailureClass::Content, |f| f.class)
    };
    crate::ai_audit::FailedPass {
        repo: report.repos.join(", "),
        pass: STAGE_GROUP_REVIEW.to_string(),
        reason: format!(
            "not started, because this inspection is not complete ({why}); the possible-duplicate \
             check did not run either, and a resume runs both"
        ),
        files_not_reviewed: 0,
        class,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    }
}

/// What the group review is estimated to cost for `sites` rows and `rules` rules on `model`, in
/// dollars, by the pre-flight's own estimate; at the batch price when the stage will run as a
/// Message Batch. `None` when the model has no list price.
pub(crate) fn group_review_estimate_usd(
    model: &str,
    sites: usize,
    rules: usize,
    cli_backend: bool,
    batched: bool,
) -> Option<f64> {
    use camerata_api_types::project::ProjectBackend;
    let price = crate::llm::models().into_iter().find(|m| m.id == model)?;
    let backend = if cli_backend {
        ProjectBackend::Cli
    } else {
        ProjectBackend::Api
    };
    let e = camerata_ui_core::scan::group_review_estimate(sites as f64, rules, backend);
    let out = e.output_tokens * camerata_ui_core::scan::output_scale(model);
    let usd = (e.input_tokens * price.price_in + out * price.price_out) / 1_000_000.0;
    Some(if batched {
        usd * crate::llm::BATCH_MULT
    } else {
        usd
    })
}

/// [`group_review_estimate_usd`] for the integration tests, which check what a run priced the
/// stage at against this figure (#719). The same function, with no change of behavior.
#[cfg(feature = "test-support")]
pub fn group_review_estimate_usd_for_tests(
    model: &str,
    sites: usize,
    rules: usize,
    cli_backend: bool,
    batched: bool,
) -> Option<f64> {
    group_review_estimate_usd(model, sites, rules, cli_backend, batched)
}

/// [`review_groups`] on a meter that continues the scan's own: the whole run's spend counts toward
/// a spend limit, and what the stage spent, was refused or lost to an outage is folded back into
/// the report's usage, ledger and failed parts. This is what the command line and the app call.
pub async fn review_groups_metered(
    report: &mut ScanReport,
    llm: &dyn LlmPort,
    cfg: &GroupReviewConfig<'_>,
    controls: &crate::cost_cap::RunControls,
) -> GroupReviewOutcome {
    let prior = report.actual_usage.clone().unwrap_or_default();
    let meter = UsageMeter::continuing(controls.clone(), &prior);
    // The stage's pause reaches the job state the UI polls, as the scan's own meter does.
    if let Some((jobs, id)) = cfg.job {
        meter.follow_job(jobs, id);
    }
    // A run the cost checkpoint paused stays paused: this fresh meter learns the stop from the
    // scan's record, so the stage sends nothing and is recorded NOT RUN (see
    // `crate::cost_checkpoint`).
    if let Some(stop) = report
        .ledger
        .cost_cap()
        .and_then(|c| c.checkpoint.as_ref())
        .filter(|c| c.stopped)
    {
        meter.seed_checkpoint_stop(stop);
    }
    let repo = report.repos.join(", ");
    // The stage is priced from the rows it will read; over the approved amount, it does not start.
    let batched = matches!(
        stage_batch::mode_and_api(llm, cfg.batch && !cfg.cli_backend, 1).0,
        stage_batch::StageMode::Batch
    );
    let stage_usd = group_review_estimate_usd(
        cfg.model,
        report.findings.len(),
        cfg.rules.len(),
        cfg.cli_backend,
        batched,
    );
    let paused = if meter.checkpoint_stopped() {
        meter.record_stage_not_run(&repo, STAGE_GROUP_REVIEW, false);
        true
    } else if meter.cap_reached() {
        // The limit itself is reached: the stage's own admission refuses each call, as before.
        false
    } else {
        stage_usd.is_some_and(|usd| meter.priced_stage_stops(&repo, STAGE_GROUP_REVIEW, usd))
    };
    let outcome = if paused {
        GroupReviewOutcome::default()
    } else {
        review_groups(report, llm, cfg, Some(&meter)).await
    };

    // Usage: the meter started from the scan's, so its snapshot is the whole run's.
    if meter.snapshot().calls > 0 {
        report.actual_usage = Some(meter.snapshot());
    }
    fold_spend_into_report(report, &meter);
    // Per-stage telemetry: this stage's row joins the scan's.
    let fresh = meter.stage_telemetry(report.code_lines);
    if !fresh.stages.is_empty() {
        let mut telemetry = report
            .ledger
            .stage_telemetry()
            .cloned()
            .unwrap_or_else(|| fresh.clone());
        for record in &fresh.stages {
            match telemetry
                .stages
                .iter_mut()
                .find(|s| s.stage == record.stage)
            {
                Some(have) => *have = record.clone(),
                None => telemetry.stages.push(record.clone()),
            }
        }
        telemetry
            .stages
            .sort_by_key(|s| Stage::ALL.iter().position(|a| *a == s.stage));
        report.ledger.record_stage_telemetry(telemetry);
        // #584: this stage's models join the run's record. A run saved before the record existed
        // starts a partial one, so this stage names its model and the export lists the run's
        // other stages as an older run's.
        let mut stages = report
            .ledger
            .model_stages()
            .cloned()
            .unwrap_or_else(crate::stage_models::RecordedStageModels::partial);
        stages.absorb(&fresh);
        report.ledger.record_model_stages(stages);
    }
    outcome
}

/// Run the group reviewer over a finished scan's report, the way the command line and the app do:
/// the model and the escalation settings come from the run's controls (the project's `review`
/// settings or the flags), the rule text from the rules the run checked, the spend limit from the
/// run's meter. Does nothing for a report with no findings. Records the model on the report's
/// provenance. Returns what the run came to, or `None` when it did not run.
///
/// Last, the severities and kinds follow what the reviewers said
/// ([`crate::follow_reviewers::follow_reviewers`], owner ruling R-7): `corpus` is the run's rule
/// set, the one its severity bounds were applied with.
#[allow(clippy::too_many_arguments)]
pub async fn review_scan_report(
    report: &mut ScanReport,
    llm: &dyn LlmPort,
    controls: &crate::cost_cap::RunControls,
    rules: &[(String, String)],
    cli_backend: bool,
    batch: bool,
    job: Option<(&crate::jobs::JobStore, &str)>,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Option<GroupReviewOutcome> {
    if report.findings.is_empty() {
        return None;
    }
    // The group reviewer reads every repo's rows at once: over an incomplete or stopped run it
    // does not start, sends nothing, and a resume runs it once over the whole set (#582).
    if let Some(why) = report.cross_repo_stage_refusal() {
        report.ledger.record_runner_notes(vec![format!(
            "{STAGE_GROUP_REVIEW}: not started, because this inspection is not complete ({why}); \
             a resume runs it once every repository has finished"
        )]);
        // The stage that did not start is unfinished work of the run, not only a note, as the
        // group reviewer's own failure is: the run stays incomplete and a client export stays
        // refused until a resume runs the group reviewer (#582). The possible-duplicate check
        // reads the group reviewer's Fixes and never runs without it, so this one part covers
        // both stages.
        report.failed_passes.push(not_started_part(report, &why));
        // The report leaves this stage in the shape a run gives it (keys and the tree built from
        // the rows, deterministic and with no model call), so the ledger saved before the seal
        // agrees with the sealed report's (#588's recheck compares the two).
        report.assign_site_keys();
        return None;
    }
    let model = controls.group_review_model_for();
    let repo_shape = format!(
        "This scan covers {} repositor{} with {} code files and about {} lines of code.",
        report.repos.len().max(1),
        if report.repos.len() > 1 { "ies" } else { "y" },
        report.files_scanned,
        report.code_lines
    );
    let cfg = GroupReviewConfig {
        model: &model,
        repo_shape: &repo_shape,
        rules,
        rank: RankSettings {
            rate_per_kloc: controls.review.escalation_rate_per_kloc,
            floor: controls.review.escalation_floor,
            counted_lines: report.code_lines,
            over_budget_reasons: controls.review.over_budget_reasons.clone(),
        },
        max_in_flight: if cli_backend {
            stage_batch::CLI_MAX_IN_FLIGHT
        } else {
            stage_batch::DEFAULT_MAX_IN_FLIGHT
        },
        cli_backend,
        batch: batch && !cli_backend,
        job,
        feedback,
    };
    let outcome = review_groups_metered(report, llm, &cfg, controls).await;
    report.provenance.group_review_model = Some(model);
    crate::follow_reviewers::follow_reviewers(&mut report.findings, corpus);
    Some(outcome)
}

/// A stand-in for the group reviewer, for scripted models in tests (no network, no spend): when
/// the request is a group review call (`system` is the group reviewer's prompt), a well-formed
/// reply that puts every site of the call in one sub-group and escalates none; when it is the
/// rule-level summary call, a summary. `None` for any other request. Deterministic, so a resumed
/// run's stored replies match.
pub fn stand_in_reply(system: Option<&str>, prompt: &str) -> Option<String> {
    let system = system?;
    if system.starts_with(&rule_summary_system_prompt()) {
        return Some(
            serde_json::json!({ "summary": "The sites of this rule share one cause." }).to_string(),
        );
    }
    if !system.starts_with(&group_review_system_prompt()) {
        return None;
    }
    let re = regex::Regex::new(r"(?m)^(\d+): ").expect("a static pattern");
    let members: Vec<usize> = re
        .captures_iter(prompt)
        .filter_map(|c| c[1].parse().ok())
        .collect();
    Some(
        serde_json::json!({
            "summary": "The sites of this rule share one cause.",
            "subgroups": [{
                "label": "All",
                "cause": "one shared cause",
                "summary": "These sites share one cause.",
                "members": members,
            }],
            "outliers": [],
            "escalations": [],
            "disagreements": [],
        })
        .to_string(),
    )
}
