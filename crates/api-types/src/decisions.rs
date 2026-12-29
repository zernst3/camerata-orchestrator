//! The reviewer's decisions on sites, and the request and response shapes of the decision routes
//! (review-tree design, sections 3.5 and 3.6; amendment A6 step 2).
//!
//! A decision is what the reviewer ruled on a site: confirmed, ignored, false positive, tech debt
//! or merged into another site. One more record is not a ruling: an engine restore puts a
//! thrown-out finding back into review. It lives on the server, in one file per project beside the
//! sealed report, never inside it. The server (`camerata_server::decisions`) and the review UI
//! share these types, so a route's real JSON output is the UI's input by construction; the
//! round-trip and wire-shape tests in the server pin that.
//!
//! # Node decisions
//!
//! A decision at a tree node ([`Scope::Node`]) writes the node record plus one per-site record
//! per member, each carrying [`Decision::inherited_from`], so every site holds the decision and
//! its reason in the file. The node record's `key` is the node id and its `applies_to` is every
//! member key at the time of the decision. A per-site record is [`Scope::Site`] with
//! `inherited_from` set; "personally reviewed" is a site-scope record with no `inherited_from`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// What the reviewer ruled on a site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionState {
    /// A real finding, agreed with.
    Confirmed,
    /// Accepted risk: not fixed, not disputed.
    Ignored,
    /// The tool was wrong.
    FalsePositive,
    /// Real, to be fixed now (pulled into the dev engine).
    TechDebtNow,
    /// Real, scheduled for later (a tracked ticket).
    TechDebtLater,
    /// The same problem as the site with this key. The row is kept and exports with a pointer.
    MergedInto(String),
    /// The reviewer put back a finding the engine threw out (an Engine Check No on a thrown-out
    /// finding, design A10 item 2 and A12 item 2). It is NOT a ruling on the finding: the row
    /// returns to normal review and is held from the client export until the reviewer decides it.
    /// Every step that throws a finding out skips a row whose key carries one, so a rerun or a
    /// re-seal never throws it out again.
    EngineRestored,
}

impl DecisionState {
    /// A state that takes the problem off the client's action list: False positive or Ignored.
    pub fn is_closing(&self) -> bool {
        matches!(self, DecisionState::FalsePositive | DecisionState::Ignored)
    }

    /// Whether a decision on a group needs a reason (D9). Confirm agrees with findings that state
    /// their own case, so its reason is optional; every other one needs it, tech debt included.
    pub fn group_needs_reason(&self) -> bool {
        !matches!(self, DecisionState::Confirmed)
    }

    /// The state in the words the screens and the server's refusals use.
    pub fn label(&self) -> &'static str {
        match self {
            DecisionState::Confirmed => "Confirmed",
            DecisionState::Ignored => "Ignored",
            DecisionState::FalsePositive => "False positive",
            DecisionState::TechDebtNow => "Tech debt, now",
            DecisionState::TechDebtLater => "Tech debt, later",
            DecisionState::MergedInto(_) => "Merged",
            DecisionState::EngineRestored => "Put back",
        }
    }
}

/// What a closing ruling (False positive or Ignored) is about. A record with no value is a
/// legacy record, written before the field existed, and is read exactly as it was then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RulingScope {
    /// Only the rule the ruling names, at its place. Other rules at the place stay open.
    ThisRule,
    /// Nothing is wrong at this place, for any rule. Chosen on purpose, with its own reason.
    WholePlace,
}

/// The id prefix of a decision on a place (`place:<id>`), the rows of several rules at one line.
pub const PLACE_PREFIX: &str = "place:";

/// Whether a row rated `severity` stops a ruling on the whole place (#333): a ruling on the whole
/// place never closes a rule rated High or Critical, and is never made at a place headed by one
/// (owner ruling 2026-11-30: each rule at such a place is decided on its own). The one home of
/// this ruling: the decision route, the app, the export and the release gate all ask it.
pub fn whole_place_blocked(severity: &str) -> bool {
    matches!(
        severity.trim().to_ascii_lowercase().as_str(),
        "high" | "critical"
    )
}

/// Whether a decision was made on one site or at a tree node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Site,
    /// A decision on the tree node with this id (`cat:...`, `rule:...`, `sub:...`).
    Node(String),
}

/// What the Engine Check's reviewer said about an unread row (design 3A.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleVerdict {
    /// A duplicate of the row with this key.
    Duplicate(String),
    FalseAlarm,
    Fine,
}

/// A client's acknowledgement of an Ignored row, set only after delivery (design 5.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientAck {
    pub by: String,
    pub at: String,
    pub note: String,
}

/// The reviewer's ruling on the standard of one rule with options, for one inspection
/// (convention model design section 4). Stored in the project file beside the decisions,
/// never inside the sealed report. The overlay applies it at review and export time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardRuling {
    pub id: String,
    pub repo: String,
    pub rule_id: String,
    pub choice: StandardChoice,
    #[serde(default)]
    pub reason: String,
    pub decided_by: String,
    pub decided_at: String,
    /// The inspection the ruling was made against. A ruling never applies to another one.
    pub run_id: String,
    pub engine_version: String,
    #[serde(default)]
    pub revoked_at: Option<String>,
}

impl StandardRuling {
    /// A ruling that has not been withdrawn.
    pub fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }
}

/// What the reviewer ruled for a rule with options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardChoice {
    /// This option is the convention for this inspection.
    Accept { option_id: String },
    /// No recommendation: the report lists the options and leaves the choice to the client.
    LeaveToClient,
}

/// `POST /api/projects/:id/standards`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostStandardReq {
    pub repo: String,
    pub rule_id: String,
    pub choice: StandardChoice,
    #[serde(default)]
    pub reason: String,
    /// The ruling the screen showed on this rule, by its id. Nothing says that it showed none. When
    /// another one is in force by now, that one stands and this one is refused (#1713).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_ruling: Option<String>,
}

/// One stored decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: String,
    /// The site key. On a node record, the node id.
    pub key: String,
    pub state: DecisionState,
    /// Required unless this is a site-scope Confirmed (and always for a node decision).
    pub reason: String,
    pub scope: Scope,
    /// Node record only: every member key the decision covers (one per-site record each). The
    /// members at the time of the decision, less `except`.
    #[serde(default)]
    pub applies_to: Vec<String>,
    /// Node record only: members the decision deliberately left out (unticked outliers, held
    /// rows). They have no per-site record, stay Unresolved, are not "new since the decision"
    /// and are never touched by revoking the node.
    #[serde(default)]
    pub except: Vec<String>,
    /// The node decision this per-site record came from.
    #[serde(default)]
    pub inherited_from: Option<String>,
    pub decided_by: String,
    pub decided_at: String,
    /// The inspection (entry id) the decision was made against.
    pub run_id: String,
    pub engine_version: String,
    /// Escalated sites: whether the reviewer needed to see it (design 4.7).
    #[serde(default)]
    pub needed_me: Option<bool>,
    #[serde(default)]
    pub sample_verdict: Option<SampleVerdict>,
    #[serde(default)]
    pub confirmed_by_client: Option<ClientAck>,
    #[serde(default)]
    pub revoked_at: Option<String>,
    /// Closing rulings only: what the ruling is about. `None` on a record that predates the
    /// field (a legacy record) and on every state that does not close the problem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruling_scope: Option<RulingScope>,
    /// Node record only: members the decision left alone because the reviewer had decided them on
    /// the row itself (a group decision never changes such a row). The reviewer can apply the
    /// group decision to them with an explicit action; until then each keeps its own decision.
    /// Shrinks as the action is taken.
    #[serde(default)]
    pub kept_own: Vec<String>,
    /// The id of the earlier record this one replaced, so the audit trail shows per row what
    /// changed. Written by the explicit apply to rows that kept their own decision (the row's own
    /// record), and by any decision on a moved row whose earlier decision was still waiting as a
    /// stale one (#798) or whose group decision did not count for it any more ([`WhyStopped`]): the
    /// earlier record stays in the file with its reason, and this link is what the detail reads to
    /// say "Replaces the earlier ...".
    #[serde(default)]
    pub replaces: Option<String>,
}

impl Decision {
    /// A record that has not been revoked.
    pub fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }

    /// Whether this is a node-scope record (the one that holds `applies_to`).
    pub fn is_node_record(&self) -> bool {
        matches!(self.scope, Scope::Node(_))
    }

    /// A closing ruling (False positive or Ignored) made on a place (#333). It is about the rules
    /// it names, so it is never applied to a rule the reviewer decided on its own.
    pub fn is_closing_place_ruling(&self) -> bool {
        matches!(&self.scope, Scope::Node(node) if node.starts_with(PLACE_PREFIX))
            && self.state.is_closing()
    }
}

/// Every live site-level record of each site key, oldest first: records not revoked and not
/// node records, and a record a group decision wrote only while its node record is live and
/// lists the key in `applies_to`.
pub fn live_by_key(decisions: &[Decision]) -> HashMap<&str, Vec<&Decision>> {
    let nodes: HashMap<&str, HashSet<&str>> = decisions
        .iter()
        .filter(|d| d.is_active() && d.is_node_record())
        .map(|d| {
            (
                d.id.as_str(),
                d.applies_to.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    let mut by_key: HashMap<&str, Vec<&Decision>> = HashMap::new();
    for d in decisions.iter().filter(|d| d.is_active()) {
        if d.is_node_record() {
            continue;
        }
        if let Some(parent) = &d.inherited_from {
            let covered = nodes
                .get(parent.as_str())
                .is_some_and(|keys| keys.contains(d.key.as_str()));
            if !covered {
                continue;
            }
        }
        by_key.entry(d.key.as_str()).or_default().push(d);
    }
    by_key
}

/// The members of the group decision `node` that an apply-to-kept would still change: each is in
/// [`Decision::kept_own`], still carries the reviewer's own decision as its latest live record, that
/// record is older than the group decision (the reviewer has not decided the row again since), and
/// it is not a merge or a restore (those stand on their own). This function applies no hold
/// check; the tree applies the current holds to its result, the offer names them at the decision,
/// and the server applies to no others, so the three agree.
///
/// A closing ruling on a place applies to none of them (#333): it is about the rules it names, so
/// "apply to kept" would close another rule under its ruling.
pub fn kept_own_applicable(decisions: &[Decision], node: &Decision) -> Vec<String> {
    if node.is_closing_place_ruling() {
        return Vec::new();
    }
    let node_at = decisions.iter().position(|d| d.id == node.id);
    let live = live_by_key(decisions);
    node.kept_own
        .iter()
        .filter(|key| {
            let Some(last) = live.get(key.as_str()).and_then(|v| v.last()) else {
                return false;
            };
            if last.inherited_from.is_some()
                || matches!(
                    last.state,
                    DecisionState::MergedInto(_) | DecisionState::EngineRestored
                )
            {
                return false;
            }
            match (decisions.iter().position(|d| d.id == last.id), node_at) {
                (Some(own_at), Some(node_at)) => own_at < node_at,
                _ => false,
            }
        })
        .cloned()
        .collect()
}

/// The decision each site key currently has: the LATEST of its live records (see
/// [`live_by_key`]). The server and the UI both work out a site's decision with this function.
pub fn effective_by_key(decisions: &[Decision]) -> HashMap<&str, &Decision> {
    latest_by_key(decisions)
        .into_iter()
        // A restore is not a ruling (see [`DecisionState::EngineRestored`]): a key whose latest
        // record is one has no decision yet.
        .filter(|(_, d)| d.state != DecisionState::EngineRestored)
        .collect()
}

/// The LATEST live record of one key, whatever its state: what [`latest_by_key`] holds for it, for
/// a caller that asks about a single row.
pub fn latest_on_row<'a>(decisions: &'a [Decision], key: &str) -> Option<&'a Decision> {
    decisions
        .iter()
        .rev()
        .filter(|d| d.is_active() && !d.is_node_record() && d.key == key)
        .find(|d| {
            d.inherited_from.as_deref().is_none_or(|parent| {
                decisions.iter().any(|n| {
                    n.id == parent
                        && n.is_active()
                        && n.is_node_record()
                        && n.applies_to.iter().any(|k| k == key)
                })
            })
        })
}

/// The LATEST live record of each key, whatever its state (a restore included).
pub fn latest_by_key(decisions: &[Decision]) -> HashMap<&str, &Decision> {
    live_by_key(decisions)
        .into_iter()
        .filter_map(|(key, records)| records.last().map(|d| (key, *d)))
        .collect()
}

/// The keys the reviewer put back after the engine threw them out and has not ruled on since:
/// the latest live record of the key is an [`DecisionState::EngineRestored`]. The row is back in
/// review and held from the client export until it is decided.
pub fn restored_undecided_keys(decisions: &[Decision]) -> HashSet<&str> {
    latest_by_key(decisions)
        .into_iter()
        .filter(|(_, d)| d.state == DecisionState::EngineRestored)
        .map(|(key, _)| key)
        .collect()
}

/// Every key the reviewer ever restored and has not revoked the restore of, decided since or not.
/// A throw-out step skips these keys for good: a rerun or a re-seal must not throw the row out
/// again.
pub fn restored_keys(decisions: &[Decision]) -> HashSet<&str> {
    live_by_key(decisions)
        .into_iter()
        .filter(|(_, records)| {
            records
                .iter()
                .any(|d| d.state == DecisionState::EngineRestored)
        })
        .map(|(key, _)| key)
        .collect()
}

/// The words every refusal of a node decision made over a stale screen contains (#1215): the
/// server writes its message with them and the app reads them to close the prompt and refresh.
pub const MEMBERS_CHANGED_FRAGMENT: &str = "changed since you opened it";

/// Whether `message` is the server's refusal of a node decision over rows added since the screen
/// was drawn.
pub fn is_members_changed(message: &str) -> bool {
    message.contains(MEMBERS_CHANGED_FRAGMENT)
}

// ── Requests and responses ────────────────────────────────────────────────────────────────

/// `POST /api/projects/:id/decisions` with one new decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewDecisionReq {
    /// Site scope: the site key is `key`. Node scope: the node id is inside the scope and `key`
    /// is ignored.
    pub scope: Scope,
    #[serde(default)]
    pub key: String,
    pub state: DecisionState,
    #[serde(default)]
    pub reason: String,
    /// Who decided; blank is recorded as `reviewer`.
    #[serde(default)]
    pub decided_by: String,
    #[serde(default)]
    pub needed_me: Option<bool>,
    #[serde(default)]
    pub sample_verdict: Option<SampleVerdict>,
    /// Node scope: site keys to leave out of the decision. Held rows are left out by the server
    /// whether or not they are listed.
    #[serde(default)]
    pub except: Vec<String>,
    /// Site scope: the inspection the reviewer was looking at when they decided. A change queued
    /// on run A and stored after run B exists still belongs to run A, so a site that moved
    /// between the two shows the decision as stale. Blank means "the latest run".
    #[serde(default)]
    pub run_id: String,
    /// When the reviewer decided (RFC3339), kept through a delayed store. Blank, or not a time,
    /// means "now". The same decision sent again with the same time (its first answer was lost)
    /// is answered with the record that is there, and written once.
    #[serde(default)]
    pub decided_at: String,
    /// Closing states only: what the ruling is about. Blank is stored as `this_rule`. A place
    /// decision that closes more than one rule needs `whole_place`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruling_scope: Option<RulingScope>,
    /// Site scope: the stale decision the reviewer saw waiting on the row when they decided (its
    /// id), so the new record names what it replaces (#798). The server works the pending stale
    /// decision out itself; a request that names a different one, names one the row no longer
    /// has, or names none while one waits, is refused, since the screen it was made on was out of
    /// date (#1713). On a group decision each row's is in [`SeenMember::stale`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// Node scope: every member of the node the screen showed when the reviewer decided, with
    /// its site key and whether the screen showed it held (#1215). The server works the members
    /// out when the request arrives, from the tree the screens show; a row added since (another
    /// tab, another reviewer) is a member the reviewer never saw, and a member whose held flag
    /// differs changed since the screen was drawn, so either is refused and the screen looks
    /// again. Required on a node decision: absent is refused. Not read on a site decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_members: Option<Vec<SeenMember>>,
    /// Site scope: the live decision the screen last saw on the row (its id, see
    /// [`latest_on_row`]), blank for a row it showed undecided. When another decision is live the
    /// request is refused (`decision_changed`), so a decision sent late, or from a screen that is
    /// out of date, never takes the place of a newer one (#1713). Absent means that none was
    /// seen, as blank does. On a node decision each row's is in [`SeenMember::decision`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_decision: Option<String>,
    /// Site scope: how severe the screen showed the row. A row that is critical or high by now and
    /// was shown less severe is not decided on that screen (`members_changed`). Absent means that
    /// the sender does not say, and nothing is compared. On a node decision each row's is in
    /// [`SeenMember::severity`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_severity: Option<String>,
}

/// One row of a node the screen showed when the reviewer decided it (#1215): the row's site key
/// and whether the screen showed it held. A row whose hold changed between the read and the
/// commit keeps its key, so the held flag is part of the stale-view guard too. So is the decision
/// it showed on the row: a row the group decision would write, decided again elsewhere since,
/// keeps the newer decision and the group decision is refused (#1713).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeenMember {
    pub key: String,
    /// The screen showed the release gate holding this row.
    pub held: bool,
    /// The live decision the screen showed on the row (its id), blank for a row it showed
    /// undecided, as in [`NewDecisionReq::seen_decision`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decision: String,
    /// The stale decision the screen showed waiting on the row (its id), blank for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stale: String,
    /// How severe the review showed the row, blank when it is not said. A screen says it again when
    /// it applies the decision to a row that kept its own ([`KeptRow::severity`]).
    /// A group decision covers a row whose severity was set on that same group only when it is said
    /// here and still so.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub severity: String,
}

impl SeenMember {
    /// A row the screen showed undecided, with nothing waiting on it.
    pub fn undecided(key: impl Into<String>, held: bool) -> Self {
        Self {
            key: key.into(),
            held,
            ..Self::default()
        }
    }
}

/// A row and the decision in force on it, for the words that tell a person what stands there now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowNow {
    pub key: String,
    /// `src/a.rs:10`, or blank for a row that is not in the latest inspection.
    #[serde(default)]
    pub place: String,
    /// The id of the live decision, blank when the row is undecided.
    #[serde(default)]
    pub decision: String,
    /// `None` for an undecided row.
    #[serde(default)]
    pub state: Option<DecisionState>,
}

impl RowNow {
    /// `src/a.rs:10 is Confirmed now`.
    fn words(&self) -> String {
        let place = match self.place.as_str() {
            "" => "a finding of an earlier inspection",
            place => place,
        };
        format!("{place} is {} now", state_word(self.state.as_ref()))
    }
}

/// The word for what stands on a row: a row put back after the engine threw it out has no
/// decision yet.
pub fn state_word(state: Option<&DecisionState>) -> &'static str {
    match state {
        None | Some(DecisionState::EngineRestored) => "Unresolved",
        Some(state) => state.label(),
    }
}

/// How many rows a sentence names before it counts the rest.
const ROWS_NAMED: usize = 5;

/// The rows and what they are now: `src/a.rs:10 is Confirmed now, src/b.rs:20 is Unresolved now
/// and 3 more rows`. Blank for no rows.
pub fn rows_now_words(rows: &[RowNow]) -> String {
    // Two rules can stand on one place, and are then one row to the reader.
    let mut said = std::collections::HashSet::new();
    let once = |r: &&RowNow| r.place.is_empty() || said.insert(r.words());
    let rows: Vec<&RowNow> = rows.iter().filter(once).collect();
    let mut named: Vec<String> = rows.iter().take(ROWS_NAMED).map(|r| r.words()).collect();
    match rows.len().saturating_sub(ROWS_NAMED) {
        0 => {}
        1 => named.push("1 more row".to_string()),
        more => named.push(format!("{more} more rows")),
    }
    match named.split_last() {
        None => String::new(),
        Some((only, [])) => only.clone(),
        Some((last, before)) => format!("{} and {last}", before.join(", ")),
    }
}

/// One disposition as the UI's onboarding draft held it. The states and buckets are the strings
/// the draft was saved with (`Confirmed`, `Ignored`, `TechDebt`, `FalsePositive`; `Later`, `Now`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftDisposition {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub bucket: String,
    /// When the reviewer decided (RFC3339), when the draft kept it. Blank when it did not: the
    /// migration then cannot say when the decision was made (#559).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decided_at: String,
}

/// `POST /api/projects/:id/decisions` with the dispositions the UI draft held, once, on the first
/// load after the upgrade (design 3.6). `migrated_from_draft` must be `true`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateDraftReq {
    pub migrated_from_draft: bool,
    pub dispositions: BTreeMap<String, DraftDisposition>,
}

/// The body of `POST /api/projects/:id/decisions`: a migration or one new decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PostDecisionsReq {
    Migrate(MigrateDraftReq),
    /// Boxed: a decision request is many times the size of a migration, and the enum is only
    /// ever one request's body (serde reads and writes the box as the value inside it).
    Decide(Box<NewDecisionReq>),
}

/// The reply to one new decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionRecorded {
    pub decision: Decision,
    /// Node decision: how many per-site records it wrote. Zero for a site decision.
    pub inherited_count: usize,
    /// How many of the records this write made replace an earlier decision that was waiting as a
    /// stale one on a moved row (#798): 0 or 1 for a site decision, up to `inherited_count` for a
    /// group decision. The app's toast says it.
    #[serde(default)]
    pub replaced: usize,
    /// Group decision: the rows it left alone because the reviewer decided them by name, with the
    /// decision each has now. What an apply to them sends back ([`ApplyKeptReq::seen`]).
    #[serde(default)]
    pub kept: Vec<KeptRow>,
}

/// The reply to a draft migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationOutcome {
    /// True when the project was already migrated: nothing was written.
    pub already_migrated: bool,
    /// How many records the migration wrote.
    pub migrated: usize,
    /// Old keys no current row matches; kept in the store under the old key, for history.
    pub unmatched: Vec<String>,
    /// Entries the draft held that are not decisions (Unresolved, or a state this build does not
    /// know); not migrated.
    pub skipped: usize,
    /// The migrated dispositions by current site key, so the UI can carry on with its session.
    pub dispositions: BTreeMap<String, DraftDisposition>,
}

/// A decision that applies to a site on the current run by an exact key match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedDecision {
    pub decision_id: String,
    pub state: DecisionState,
    pub reason: String,
    pub inherited_from: Option<String>,
}

/// A member of a decided node that was not in the node decision's `applies_to`: it is new since
/// the decision and stays Unresolved ("12 new since you confirmed this group on 11-04").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSinceDecision {
    pub decision_id: String,
    pub node_id: String,
    pub decided_at: String,
}

/// The prior decision of a site that moved (or whose snippet changed): shown with the prior
/// value, never applied (D10). The site stays Unresolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleDecision {
    pub decision_id: String,
    /// The key the decision was made under.
    pub from_key: String,
    pub state: DecisionState,
    pub reason: String,
    pub decided_at: String,
    pub inherited_from: Option<String>,
}

/// Why the decision a group gave a row does not count for the row any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyStopped {
    /// The row became critical or high, or critical from high, after the group was decided.
    SeverityWentUp,
    /// The check before an export did not find the code the row quotes, after the group was decided.
    CodeNotFound,
    /// The row is critical, high or unsure now, and the decision was made on a rule, an area or a
    /// place: such a decision never covers a row like that.
    NeedsItsOwn,
}

impl WhyStopped {
    /// What happened, for the reviewer: `its severity went up after the group was decided`.
    pub fn phrase(self) -> &'static str {
        match self {
            Self::SeverityWentUp => "its severity went up after the group was decided",
            Self::CodeNotFound => {
                "the check before an export did not find its code, after the group was decided"
            }
            Self::NeedsItsOwn => {
                "it is critical, high or unsure now, and a decision on a whole rule, area or place \
                 does not cover that"
            }
        }
    }

    /// Why the export waits for the row, for its list: `decide it again: its severity ...`.
    pub fn decide_again(self) -> String {
        format!("decide it again: {}", self.phrase())
    }
}

/// The decision a group gave a row, which does not count for the row any more. The row is
/// Unresolved beside it. The record stays, and it is what stands on the row for the next decision:
/// a screen names it as the one it showed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedDecision {
    pub decision: AppliedDecision,
    pub why: WhyStopped,
}

/// What the decisions say about one site of the current run. A site with nothing to report has
/// no standing and is Unresolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteStanding {
    pub key: String,
    #[serde(default)]
    pub decision: Option<AppliedDecision>,
    #[serde(default)]
    pub new_since_decision: Option<NewSinceDecision>,
    #[serde(default)]
    pub stale: Option<StaleDecision>,
    /// The group's decision when it does not count for the site any more; [`Self::decision`] is
    /// `None` then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<StoppedDecision>,
}

impl SiteStanding {
    /// The record in force on the site, whether or not it still counts.
    pub fn in_force(&self) -> Option<&AppliedDecision> {
        let stopped = self.stopped.as_ref().map(|s| &s.decision);
        self.decision.as_ref().or(stopped)
    }

    /// The decision does not count any more: the site is open again beside it.
    pub fn stop(&mut self, why: WhyStopped) {
        if let Some(decision) = self.decision.take() {
            self.stopped = Some(StoppedDecision { decision, why });
        }
    }

    /// No decision applies: the site is Unresolved (it may still carry a marker).
    pub fn is_unresolved(&self) -> bool {
        self.decision.is_none()
    }
}

/// `GET /api/projects/:id/decisions`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DecisionsResp {
    /// Every record, revoked ones included (history), in the order they were written.
    pub decisions: Vec<Decision>,
    /// The sites of the latest inspection that have a decision, a marker or a stale decision.
    pub standings: Vec<SiteStanding>,
    /// Whether the draft migration has run for this project.
    pub migrated_from_draft: bool,
    /// The newest inspection (entry id), or blank when there is none: the run a screen opened
    /// now is showing.
    #[serde(default)]
    pub latest_run_id: String,
}

/// A change the review screen has made that the decision store does not hold yet. The export
/// request lists them; the release gate refuses to export while any exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsyncedChange {
    pub key: String,
    pub change: UnsyncedKind,
    /// When the reviewer decided it. An earlier inspection waits only for what was decided before
    /// the next one replaced it. Blank when that is not known, and for an undo.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decided_at: String,
}

/// What an unsynced change is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsyncedKind {
    /// A decision (or an edit of one) the store has not accepted.
    Decision,
    /// An undo whose revoke the store has not accepted: the store would still export the earlier
    /// decision.
    Undo,
}

/// `POST /api/projects/:id/decisions/:id/needed-me`: whether the reviewer needed to see an
/// escalated site (spec section 6, "Needed me"). It changes the flag on the record in place and
/// nothing else about it: not the ruling, the reason, the time, nor a client's acknowledgement.
/// The reply is the updated [`Decision`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeededMeReq {
    pub needed_me: bool,
}

/// `POST /api/projects/:id/decisions/:id/revoke`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RevokeReq {
    #[serde(default)]
    pub by: String,
    /// Take the whole row back to Unresolved: this record and every earlier one of its row, on
    /// that row only, in one write. Refused (`decision_changed`) when this record is no longer
    /// the one in force there, so a decision made elsewhere since is never taken back with it
    /// (#1713).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_row: bool,
}

/// `POST /api/projects/:id/decisions/:id/apply-to-kept`: apply a group decision to the rows that
/// kept their own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApplyKeptReq {
    /// The per-repository Fix whose rows the action is for. Required when the decision was made on
    /// a Fix before the split by repository (#612).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// The rows the offer was about and the own decision each had then ([`DecisionRecorded::kept`]).
    /// A row decided again since keeps the newer decision and the request is refused (#1713).
    /// Required: absent is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Vec<KeptRow>>,
    /// When the reviewer asked for it, for a request that had to wait: a row that was raised since
    /// was not shown that severe. Blank means now.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decided_at: String,
}

/// A row that kept its own decision under a group decision, and which one that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptRow {
    pub key: String,
    pub decision: String,
    /// How severe the screen showed the row. One that is critical or high by now and was less
    /// severe there is refused, as it is for a group decision. Blank: not said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub severity: String,
}

/// The reply to a revoke: the ids revoked (the record itself, and for a node decision every
/// per-site record it wrote).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokeResp {
    pub revoked: Vec<String>,
    pub revoked_at: String,
    /// The rows of what was taken back that were decided again since: the newer decision was in
    /// force and still is, so the undo did not change them (#1713). The screen says so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decided_since: Vec<RowNow>,
}

/// The code of the refusal of a site decision whose `replaces` names a stale decision that is no
/// longer the one waiting on the row (#798): another tab or person decided or discarded it since
/// the row was read. The app reads the lane again on it, so the next press sees the row as it is.
pub const REPLACES_CHANGED_CODE: &str = "replaces_changed";

/// The words of that refusal, the same on the server and in the app.
pub const REPLACES_CHANGED_MESSAGE: &str = "The earlier decision this row showed is no longer the \
     one waiting on it. Nothing was recorded. Read the row again and decide.";

/// The code of the refusal of a decision on a row that was decided again since the screen read it
/// (`NewDecisionReq::seen_decision`).
pub const DECISION_CHANGED_CODE: &str = "decision_changed";

/// The words of that refusal where nobody can name the row and what stands on it. The server's
/// own refusals name both ([`decision_changed_words`]).
pub const DECISION_CHANGED_MESSAGE: &str =
    "Another decision was made on this row meanwhile. It stands and this one was not recorded.";

/// The refusal of a ruling on a rule's standard over one its sender's screen did not show.
pub const RULING_CHANGED_MESSAGE: &str =
    "Someone changed the choice for this rule elsewhere after you looked. That stands and yours \
     was not recorded. Look again, and choose again if you do not agree.";

/// How every sentence of [`decision_changed_words`] begins.
const DECISION_CHANGED_START: &str = "Decided elsewhere after you looked: ";

/// The refusal of a decision over rows that were decided (or taken back) elsewhere: which rows,
/// what they are now, and what to do.
pub fn decision_changed_words(rows: &[RowNow]) -> String {
    if rows.is_empty() {
        return DECISION_CHANGED_MESSAGE.to_string();
    }
    format!(
        "{DECISION_CHANGED_START}{}. That stands and yours was not recorded. Look again, and \
         decide again if you do not agree.",
        rows_now_words(rows)
    )
}

/// Error code of the refusal of a decision that the store has as taken back: a request that arrives
/// late, or a second time, must not put back what the reviewer took back.
pub const ALREADY_TAKEN_BACK_CODE: &str = "already_taken_back";

/// The words of that refusal.
pub const TAKEN_BACK_BEFORE_MESSAGE: &str =
    "This decision was taken back before, so it was not recorded again. Decide again if you want it.";

/// How a refused undo of a decision that was taken back before starts.
pub const ALREADY_TAKEN_BACK_START: &str = "This was already taken back elsewhere: ";

/// Whether `message` says that the decision was taken back before.
pub fn is_already_taken_back(message: &str) -> bool {
    message.contains(ALREADY_TAKEN_BACK_START)
}

/// What an undo says about the rows it left alone, because they were decided again after the
/// decision it took back ([`RevokeResp::decided_since`]). `None` when there are none.
pub fn decided_since_words(rows: &[RowNow]) -> Option<String> {
    (!rows.is_empty()).then(|| {
        format!(
            "Decided again after the decision you took back: {}. That stands.",
            rows_now_words(rows)
        )
    })
}

/// Whether `message` says that a decision was refused because another one was made meanwhile.
pub fn is_decision_changed(message: &str) -> bool {
    message == DECISION_CHANGED_MESSAGE || message.contains(DECISION_CHANGED_START)
}

/// The body of every refusal from the decision routes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionError {
    pub ok: bool,
    /// A short machine-readable reason (`reason_required`, `unknown_node`, `not_found`, ...).
    pub code: String,
    pub message: String,
    /// The rows that were decided elsewhere, when that is why the request was refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<RowNow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Decision {
        Decision {
            ruling_scope: None,
            id: "dec-000001".into(),
            key: "sub:SEC-1/0".into(),
            state: DecisionState::TechDebtLater,
            reason: "scheduled for the Q1 auth work".into(),
            scope: Scope::Node("sub:SEC-1/0".into()),
            applies_to: vec!["k1".into(), "k2".into()],
            except: vec!["k3".into()],
            inherited_from: None,
            decided_by: "zach".into(),
            decided_at: "2026-11-02T10:00:00Z".into(),
            run_id: "insp-1".into(),
            engine_version: "0.1.0".into(),
            needed_me: None,
            sample_verdict: Some(SampleVerdict::Duplicate("k9".into())),
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        }
    }

    /// The wire shape of a decision is pinned: any change to a field name or an enum spelling is
    /// a change to what the UI and the stored files read, and must be made on purpose.
    #[test]
    fn the_decision_wire_shape_is_pinned() {
        let got = serde_json::to_value(sample()).unwrap();
        let want = serde_json::json!({
            "id": "dec-000001",
            "key": "sub:SEC-1/0",
            "state": "tech_debt_later",
            "reason": "scheduled for the Q1 auth work",
            "scope": { "node": "sub:SEC-1/0" },
            "applies_to": ["k1", "k2"],
            "except": ["k3"],
            "inherited_from": null,
            "decided_by": "zach",
            "decided_at": "2026-11-02T10:00:00Z",
            "run_id": "insp-1",
            "engine_version": "0.1.0",
            "needed_me": null,
            "sample_verdict": { "duplicate": "k9" },
            "confirmed_by_client": null,
            "revoked_at": null,
            "kept_own": [],
            "replaces": null
        });
        assert_eq!(got, want);
        let back: Decision = serde_json::from_value(want).unwrap();
        assert_eq!(back, sample());
    }

    #[test]
    fn the_request_and_standing_wire_shapes_are_pinned() {
        let req = serde_json::json!({
            "scope": "site",
            "key": "k1",
            "state": { "merged_into": "k2" },
            "reason": "same cause"
        });
        let parsed: PostDecisionsReq = serde_json::from_value(req).unwrap();
        let PostDecisionsReq::Decide(decide) = parsed else {
            panic!("a site decision is read as a decision");
        };
        assert!(
            matches!(&decide.state, DecisionState::MergedInto(t) if t == "k2"),
            "{decide:?}"
        );

        let migrate = serde_json::json!({
            "migrated_from_draft": true,
            "dispositions": { "old": { "state": "Ignored", "reason": "r", "bucket": "Later" } }
        });
        assert!(matches!(
            serde_json::from_value::<PostDecisionsReq>(migrate).unwrap(),
            PostDecisionsReq::Migrate(_)
        ));

        let standing = SiteStanding {
            key: "k".into(),
            decision: None,
            new_since_decision: Some(NewSinceDecision {
                decision_id: "dec-000002".into(),
                node_id: "rule:SEC-1".into(),
                decided_at: "2026-11-04T09:00:00Z".into(),
            }),
            stale: None,
            stopped: None,
        };
        assert_eq!(
            serde_json::to_value(&standing).unwrap(),
            serde_json::json!({
                "key": "k",
                "decision": null,
                "new_since_decision": {
                    "decision_id": "dec-000002",
                    "node_id": "rule:SEC-1",
                    "decided_at": "2026-11-04T09:00:00Z"
                },
                "stale": null
            })
        );
        assert!(standing.is_unresolved());
    }

    /// #1215: the screen's list of members rides in `seen_members` with each member's held flag,
    /// and the words the server's refusal ends with are the ones the app looks for.
    #[test]
    fn the_member_list_is_on_the_wire_and_the_refusal_is_recognised() {
        let mut new: NewDecisionReq = serde_json::from_value(serde_json::json!({
            "scope": { "node": "place:abc" },
            "state": "confirmed",
            "reason": "r",
            "seen_members": [
                { "key": "k1", "held": false },
                { "key": "k2", "held": true }
            ]
        }))
        .unwrap();
        assert_eq!(
            new.seen_members,
            Some(vec![
                SeenMember::undecided("k1", false),
                SeenMember::undecided("k2", true),
            ])
        );
        assert_eq!(
            serde_json::to_value(&new).unwrap()["seen_members"],
            serde_json::json!([
                { "key": "k1", "held": false },
                { "key": "k2", "held": true }
            ])
        );
        // A member without its held flag is refused, not read as unheld.
        assert!(serde_json::from_value::<NewDecisionReq>(serde_json::json!({
            "scope": { "node": "place:abc" },
            "state": "confirmed",
            "reason": "r",
            "seen_members": [{ "key": "k1" }]
        }))
        .is_err());
        new.seen_members = None;
        assert!(serde_json::to_value(&new)
            .unwrap()
            .get("seen_members")
            .is_none());
        assert!(is_members_changed(
            "This place changed since you opened it: 1 row added. Look again and decide."
        ));
        assert!(is_members_changed(
            "This place changed since you opened it: the held state of 1 row changed. Look again \
             and decide."
        ));
        assert!(!is_members_changed("This decision needs a reason."));
    }

    /// #1713: what a screen showed on each row rides along, and a body without it says that
    /// nothing was seen.
    #[test]
    fn what_a_screen_saw_is_on_the_wire() {
        let member = SeenMember {
            decision: "dec-000001".into(),
            stale: "dec-000002".into(),
            ..SeenMember::undecided("k1", true)
        };
        assert_eq!(
            serde_json::to_value(&member).unwrap(),
            serde_json::json!({
                "key": "k1", "held": true, "decision": "dec-000001", "stale": "dec-000002"
            })
        );
        let bare: SeenMember =
            serde_json::from_value(serde_json::json!({ "key": "k1", "held": false })).unwrap();
        assert_eq!(bare, SeenMember::undecided("k1", false));
        let whole = RevokeReq {
            whole_row: true,
            ..RevokeReq::default()
        };
        assert_eq!(
            serde_json::to_value(whole).unwrap(),
            serde_json::json!({ "by": "", "whole_row": true })
        );
        let apply = ApplyKeptReq {
            fix: None,
            seen: Some(vec![KeptRow {
                key: "k1".into(),
                decision: "dec-000001".into(),
                severity: "medium".into(),
            }]),
            decided_at: String::new(),
        };
        assert_eq!(
            serde_json::to_value(apply).unwrap(),
            serde_json::json!({
                "seen": [{ "key": "k1", "decision": "dec-000001", "severity": "medium" }]
            })
        );
        // One a saved draft holds from before says no severity.
        let before: KeptRow =
            serde_json::from_value(serde_json::json!({ "key": "k1", "decision": "d" })).unwrap();
        assert_eq!(before.severity, "");
    }

    #[test]
    fn a_refusal_names_the_rows_and_what_they_are_now() {
        let row = |n: usize, state| RowNow {
            key: format!("k{n}"),
            place: format!("src/a.rs:{n}"),
            decision: String::new(),
            state,
        };
        assert_eq!(rows_now_words(&[]), "");
        assert_eq!(decision_changed_words(&[]), DECISION_CHANGED_MESSAGE);
        let one = [row(1, Some(DecisionState::Confirmed))];
        let words = decision_changed_words(&one);
        assert_eq!(
            words,
            "Decided elsewhere after you looked: src/a.rs:1 is Confirmed now. That stands and \
             yours was not recorded. Look again, and decide again if you do not agree."
        );
        assert!(is_decision_changed(&words) && is_decision_changed(DECISION_CHANGED_MESSAGE));
        assert!(!is_decision_changed("This decision needs a reason."));
        let two = [
            row(1, None),
            RowNow {
                place: String::new(),
                ..row(2, Some(DecisionState::EngineRestored))
            },
        ];
        assert_eq!(
            rows_now_words(&two),
            "src/a.rs:1 is Unresolved now and a finding of an earlier inspection is Unresolved now"
        );
        assert!(is_already_taken_back(&format!(
            "{ALREADY_TAKEN_BACK_START}a."
        )));
        assert_eq!(decided_since_words(&[]), None);
        assert_eq!(
            decided_since_words(&one).as_deref(),
            Some(
                "Decided again after the decision you took back: src/a.rs:1 is Confirmed now. \
                 That stands."
            )
        );
        let many: Vec<RowNow> = (1..=8).map(|n| row(n, None)).collect();
        let words = rows_now_words(&many);
        assert!(
            words.ends_with("src/a.rs:5 is Unresolved now and 3 more rows"),
            "{words}"
        );
        assert!(rows_now_words(&many[..6]).ends_with("and 1 more row"));
        // Two rules on one place, both decided alike, are said once.
        let twice = [many[0].clone(), many[0].clone()];
        assert_eq!(rows_now_words(&twice), rows_now_words(&many[..1]));
    }

    /// The response and request bodies the routes exchange, pinned field by field. A rename here
    /// is a change to what the UI sends and reads and must be made on purpose.
    #[test]
    fn the_route_bodies_wire_shapes_are_pinned() {
        let new = NewDecisionReq {
            seen_severity: None,
            seen_members: None,
            seen_decision: None,
            replaces: None,
            ruling_scope: None,
            scope: Scope::Node("rule:SEC-1".into()),
            key: String::new(),
            state: DecisionState::Confirmed,
            reason: "pattern reviewed".into(),
            decided_by: "zach".into(),
            needed_me: Some(true),
            sample_verdict: Some(SampleVerdict::FalseAlarm),
            except: vec!["k7".into()],
            run_id: "insp-1".into(),
            decided_at: "2026-11-02T09:00:00Z".into(),
        };
        assert_eq!(
            serde_json::to_value(&new).unwrap(),
            serde_json::json!({
                "scope": { "node": "rule:SEC-1" },
                "key": "",
                "state": "confirmed",
                "reason": "pattern reviewed",
                "decided_by": "zach",
                "needed_me": true,
                "sample_verdict": "false_alarm",
                "except": ["k7"],
                "run_id": "insp-1",
                "decided_at": "2026-11-02T09:00:00Z"
            })
        );

        let mut dispositions = BTreeMap::new();
        dispositions.insert(
            "site".to_string(),
            DraftDisposition {
                state: "Ignored".into(),
                reason: "r".into(),
                bucket: "Later".into(),
                decided_at: String::new(),
            },
        );
        assert_eq!(
            serde_json::to_value(MigrateDraftReq {
                migrated_from_draft: true,
                dispositions: dispositions.clone(),
            })
            .unwrap(),
            serde_json::json!({
                "migrated_from_draft": true,
                "dispositions": { "site": { "state": "Ignored", "reason": "r", "bucket": "Later" } }
            })
        );
        assert_eq!(
            serde_json::to_value(MigrationOutcome {
                already_migrated: false,
                migrated: 2,
                unmatched: vec!["old".into()],
                skipped: 1,
                dispositions,
            })
            .unwrap(),
            serde_json::json!({
                "already_migrated": false,
                "migrated": 2,
                "unmatched": ["old"],
                "skipped": 1,
                "dispositions": { "site": { "state": "Ignored", "reason": "r", "bucket": "Later" } }
            })
        );
        assert_eq!(
            serde_json::to_value(RevokeResp {
                revoked: vec!["dec-000001".into(), "dec-000001.00000".into()],
                revoked_at: "2026-11-05T08:00:00Z".into(),
                decided_since: Vec::new(),
            })
            .unwrap(),
            serde_json::json!({
                "revoked": ["dec-000001", "dec-000001.00000"],
                "revoked_at": "2026-11-05T08:00:00Z"
            })
        );
        assert_eq!(
            serde_json::to_value(DecisionError {
                ok: false,
                code: "reason_required".into(),
                message: "m".into(),
                rows: Vec::new(),
            })
            .unwrap(),
            serde_json::json!({ "ok": false, "code": "reason_required", "message": "m" })
        );
        assert_eq!(
            serde_json::to_value(DecisionsResp::default()).unwrap(),
            serde_json::json!({
                "decisions": [],
                "standings": [],
                "migrated_from_draft": false,
                "latest_run_id": ""
            })
        );
        assert_eq!(
            serde_json::to_value(StaleDecision {
                decision_id: "d".into(),
                from_key: "k".into(),
                state: DecisionState::MergedInto("t".into()),
                reason: "r".into(),
                decided_at: "t0".into(),
                inherited_from: Some("n".into()),
            })
            .unwrap(),
            serde_json::json!({
                "decision_id": "d",
                "from_key": "k",
                "state": { "merged_into": "t" },
                "reason": "r",
                "decided_at": "t0",
                "inherited_from": "n"
            })
        );
        assert_eq!(
            serde_json::to_value(UnsyncedChange {
                key: "k".into(),
                change: UnsyncedKind::Undo,
                decided_at: String::new(),
            })
            .unwrap(),
            serde_json::json!({ "key": "k", "change": "undo" })
        );
        assert_eq!(
            serde_json::to_value(UnsyncedChange {
                key: "k".into(),
                change: UnsyncedKind::Decision,
                decided_at: "t0".into(),
            })
            .unwrap(),
            serde_json::json!({ "key": "k", "change": "decision", "decided_at": "t0" })
        );
        assert_eq!(
            serde_json::to_value(AppliedDecision {
                decision_id: "d".into(),
                state: DecisionState::Ignored,
                reason: "r".into(),
                inherited_from: None,
            })
            .unwrap(),
            serde_json::json!({
                "decision_id": "d",
                "state": "ignored",
                "reason": "r",
                "inherited_from": null
            })
        );
    }

    /// The effective decision of a site is the latest record that is not revoked, and a record a
    /// group decision wrote counts only while its node record is live and lists the key.
    #[test]
    fn the_effective_decision_is_the_latest_live_record() {
        let mut node = sample();
        node.id = "n1".into();
        node.applies_to = vec!["a".into()];
        let inherited = |id: &str, key: &str| Decision {
            id: id.into(),
            key: key.into(),
            scope: Scope::Site,
            applies_to: Vec::new(),
            inherited_from: Some("n1".into()),
            state: DecisionState::Confirmed,
            ..sample()
        };
        let own = |id: &str, key: &str, state: DecisionState| Decision {
            id: id.into(),
            key: key.into(),
            scope: Scope::Site,
            applies_to: Vec::new(),
            inherited_from: None,
            state,
            ..sample()
        };
        let records = vec![
            node.clone(),
            inherited("n1.0", "a"),
            // Not in the node record's applies_to: ignored.
            inherited("n1.1", "b"),
            own("d2", "a", DecisionState::Ignored),
        ];
        let map = effective_by_key(&records);
        assert_eq!(map.len(), 1);
        assert_eq!(map["a"].id, "d2", "the later ruling wins");

        let mut revoked_node = node;
        revoked_node.revoked_at = Some("t".into());
        let dead = [revoked_node, inherited("n1.0", "a")];
        let map = effective_by_key(&dead);
        assert!(
            map.is_empty(),
            "a record of a revoked group decision is dead"
        );
    }

    fn record(id: &str, key: &str, state: DecisionState) -> Decision {
        Decision {
            id: id.into(),
            key: key.into(),
            state,
            scope: Scope::Site,
            applies_to: Vec::new(),
            except: Vec::new(),
            inherited_from: None,
            ..sample()
        }
    }

    /// A restore is not a ruling: the key has no effective decision, so every reader (the apply
    /// step, the release gate, the export) sees it as undecided. It is held until a ruling is
    /// recorded after it, and it keeps protecting the row from a second throw-out either way.
    #[test]
    fn an_engine_restore_is_not_a_ruling_and_is_held_until_decided() {
        let restored = record("d1", "a", DecisionState::EngineRestored);
        let only = [restored.clone()];
        assert!(
            effective_by_key(&only).is_empty(),
            "a restore decides nothing"
        );
        assert!(restored_undecided_keys(&only).contains("a"));
        assert!(restored_keys(&only).contains("a"));

        let ruled = [
            restored.clone(),
            record("d2", "a", DecisionState::Confirmed),
        ];
        assert_eq!(effective_by_key(&ruled)["a"].id, "d2");
        assert!(
            restored_undecided_keys(&ruled).is_empty(),
            "a later ruling releases the hold"
        );
        assert!(
            restored_keys(&ruled).contains("a"),
            "the row stays protected from a second throw-out"
        );

        // A restore after a ruling puts the row back to undecided: the ruling was about the
        // engine's earlier answer.
        let again = [
            record("d1", "a", DecisionState::Confirmed),
            record("d2", "a", DecisionState::EngineRestored),
        ];
        assert!(effective_by_key(&again).is_empty());
        assert!(restored_undecided_keys(&again).contains("a"));

        // A revoked restore protects nothing.
        let mut revoked = restored;
        revoked.revoked_at = Some("t".into());
        assert!(restored_keys(&[revoked.clone()]).is_empty());
        assert!(restored_undecided_keys(&[revoked]).is_empty());
    }

    #[test]
    fn the_restore_state_wire_name_is_pinned() {
        assert_eq!(
            serde_json::to_value(DecisionState::EngineRestored).unwrap(),
            serde_json::json!("engine_restored")
        );
    }

    /// Convention model design section 4 (step 1): the ruling wire shape.
    #[test]
    fn convention_model_standard_ruling_round_trips() {
        let r = StandardRuling {
            id: "std-000001".into(),
            repo: "r".into(),
            rule_id: "ARCH-X-1".into(),
            choice: StandardChoice::Accept {
                option_id: "par".into(),
            },
            reason: "we run in parallel".into(),
            decided_by: "z".into(),
            decided_at: "2026-11-20T00:00:00Z".into(),
            run_id: "run-1".into(),
            engine_version: "1".into(),
            revoked_at: None,
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["choice"]["accept"]["option_id"], "par");
        let back: StandardRuling = serde_json::from_value(v).unwrap();
        assert_eq!(back, r);
        let left = serde_json::to_value(StandardChoice::LeaveToClient).unwrap();
        assert_eq!(left, serde_json::json!("leave_to_client"));
        assert!(r.is_active());
        let req: PostStandardReq = serde_json::from_str(
            r#"{"repo":"r","rule_id":"R","choice":"leave_to_client","reason":"x"}"#,
        )
        .unwrap();
        assert_eq!(req.choice, StandardChoice::LeaveToClient);
    }
}
