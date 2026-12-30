//! The server-side decision store (review-tree design D7, D9, D10 and sections 3.5 and 3.6).
//!
//! A reviewer's decision on a site is not part of the sealed report and not part of the UI's
//! draft: it lives here, one file per project
//! (`<data_dir>/camerata/decisions/<project_id>.json`), beside the inspection store. The store
//! follows [`crate::inspections::InspectionStore`]'s pattern: an in-memory mirror behind a
//! mutex, written through atomically (temp file, then rename) while the lock is held, so a crash
//! leaves the old file or the new one and never half of each. A write that cannot be persisted
//! leaves the in-memory copy as it was and returns the error.
//!
//! # Records
//!
//! The store is append-only. A decision at a site is one record. A decision at a tree node is
//! the node record plus one per-site record per member, each carrying `inherited_from`, so every
//! site holds the decision and its reason in the file. Revoking a node decision revokes every
//! record it wrote. For a site, the LATEST record that is not revoked is its decision, so a
//! reviewer's later ruling on one site overrides an earlier batch, and revoking that ruling
//! brings the batch's back.
//!
//! # Reruns
//!
//! [`apply_decisions`] reads the store against a new run's tree. A decision applies to a site
//! only on an EXACT key match, and an inherited record only when its key is in the node
//! decision's `applies_to`. A member of a decided node that is not in `applies_to` is Unresolved
//! and carries the `new_since_decision` marker. A site that moved (the neighbourhood match
//! [`crate::review_tree::match_runs`] writes to `key_links.json`) shows its prior decision as
//! stale and stays Unresolved (D10): shown, never applied silently.
//!
//! # The release gate
//!
//! [`StoreDecisions`] answers the release gate's [`ReviewerDecisions`] question from the store.
//! The gate still reads the export request's dispositions; the swap is a later work order.

#[cfg(test)]
mod all_calls_tests;
mod apply;
mod migrate;
#[cfg(test)]
mod replaces_tests;
pub(crate) mod routes;
mod seen;
#[cfg(test)]
mod seen_tests;
pub(crate) mod stale;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod wo8_tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::stamped::{Stamp, Stamped, StampedGuard};

use seen::{is_this_decision, row_now, unseen_on, was_taken_back, written_before};
pub use seen::{Moves, Written};

pub(crate) use apply::made_last;
pub use apply::{
    apply_decisions, apply_to, effective_dispositions, read_key_links, wire_dispositions,
    AppliedDecisions, DispositionDisagreement, EffectiveDispositions, StoreDecisions,
};
pub use camerata_api_types::decisions::*;
pub use migrate::{
    disposition_state, legacy_finding_key, translate_draft, DraftTranslation, MIGRATED_BY,
    MIGRATED_DATED_BY,
};

/// On-disk schema version of one project's decision file.
const FILE_VERSION: u32 = 1;

/// Who a decision is recorded as made by when the request names no one.
pub const DEFAULT_DECIDER: &str = "reviewer";

/// What a write needs to stamp on the records it makes.
#[derive(Debug, Clone, Copy)]
pub struct DecisionCtx<'a> {
    /// The inspection (entry id) the decision is made against.
    pub run_id: &'a str,
    pub engine_version: &'a str,
    /// RFC3339 time of the write. Passed in so the store never reads the clock.
    pub now: &'a str,
}

/// Why a write to the store was refused.
#[derive(Debug, thiserror::Error)]
pub enum DecisionStoreError {
    #[error("{0}")]
    ReasonRequired(&'static str),
    #[error("a decision needs the key of the site it is about")]
    KeyRequired,
    #[error("merging a site into another needs the other site's key, and not its own")]
    MergeTargetInvalid,
    #[error("a merge is decided one site at a time, never for a whole group")]
    NodeMerge,
    #[error("This group is not in the latest inspection.")]
    UnknownNode(String),
    #[error("This group has no rows to decide.")]
    EmptyNode(String),
    #[error("This decision is not there any more.")]
    NotFound(String),
    /// The store has this very decision and it was taken back. It came late, or a second time.
    #[error("{TAKEN_BACK_BEFORE_MESSAGE}")]
    TakenBackBefore,
    /// A decision landed at the same moment on an inspection whose rows were not linked yet. The
    /// routes link again and write again; a sender hears of it only when that goes on and on.
    #[error(
        "Another decision was stored at the same moment and yours was not recorded. Decide again."
    )]
    DecidedMeanwhile,
    /// Rows the write would have decided (or taken back) were decided elsewhere since the sender
    /// saw them. Each is given with what stands on it now. Nothing was written.
    #[error("{DECISION_CHANGED_MESSAGE}")]
    DecisionChanged(Vec<RowNow>),
    /// A stale decision waits on these rows that the sender's screen did not show.
    #[error("{REPLACES_CHANGED_MESSAGE}")]
    StaleChanged(Vec<RowNow>),
    /// Another ruling on the standard is in force than the one the sender's screen showed.
    #[error("{RULING_CHANGED_MESSAGE}")]
    RulingChanged,
    /// The record was taken back before. The row is given with what stands on it now.
    #[error("this decision was already taken back")]
    AlreadyTakenBack(RowNow),
    #[error("decision {0} is already revoked")]
    AlreadyRevoked(String),
    #[error("only an Ignored decision can be acknowledged by the client, and {0} is not one")]
    AckNeedsIgnored(String),
    #[error("a client acknowledgement names who acknowledged it")]
    AckNeedsWho,
    #[error("\"needed me\" is a flag on one site's decision, and {0} is a group decision")]
    NeededMeNeedsSite(String),
    #[error("decision {0} was already acknowledged by the client")]
    AlreadyAcknowledged(String),
    #[error(
        "the decision file for this project is damaged and was moved aside; nothing was changed"
    )]
    Corrupt,
    #[error("the decisions could not be saved: {0}")]
    Persist(#[from] std::io::Error),
}

impl DecisionStoreError {
    /// The short machine-readable code the routes put in their error body.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ReasonRequired(_) => "reason_required",
            Self::KeyRequired => "key_required",
            Self::MergeTargetInvalid => "merge_target_invalid",
            Self::NodeMerge => "merge_is_per_site",
            Self::UnknownNode(_) => "unknown_node",
            Self::EmptyNode(_) => "empty_node",
            Self::NotFound(_) => "not_found",
            Self::DecisionChanged(_) => DECISION_CHANGED_CODE,
            Self::StaleChanged(_) => REPLACES_CHANGED_CODE,
            Self::RulingChanged => "ruling_changed",
            Self::TakenBackBefore => ALREADY_TAKEN_BACK_CODE,
            Self::DecidedMeanwhile => "decided_meanwhile",
            Self::AlreadyTakenBack(_) => "already_revoked",
            Self::AlreadyRevoked(_) => "already_revoked",
            Self::AckNeedsIgnored(_) => "ack_needs_ignored",
            Self::AckNeedsWho => "ack_needs_who",
            Self::NeededMeNeedsSite(_) => "needed_me_needs_site",
            Self::AlreadyAcknowledged(_) => "already_acknowledged",
            Self::Corrupt => "store_corrupt",
            Self::Persist(_) => "persist_failed",
        }
    }
}

/// One project's records and whether the draft migration has run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ProjectDecisions {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    decisions: Vec<Decision>,
    /// When the UI draft's dispositions were migrated into this file (once, ever).
    #[serde(default)]
    migrated_from_draft_at: Option<String>,
    /// The reviewer's rulings on the standard of rules with options (convention model design
    /// 2026-11-20, section 5). No file version bump: an older file reads with none.
    #[serde(default)]
    standards: Vec<camerata_api_types::decisions::StandardRuling>,
}

/// File-backed store of decisions, one file per project. `Clone` is a shallow handle.
#[derive(Clone, Default)]
pub struct DecisionStore {
    /// `None` = in-memory only (tests, no resolvable data dir).
    dir: Option<Arc<PathBuf>>,
    mem: Arc<Stamped<BTreeMap<String, ProjectDecisions>>>,
    /// File stems (see [`crate::inspections::file_stem`]) of project files that did not parse
    /// when the store opened. The file was moved aside; the project's decisions are UNKNOWN, not
    /// empty, so every read and write for it is refused until the file is restored and the app
    /// restarted. Never auto-created over.
    corrupt: Arc<std::collections::BTreeSet<String>>,
}

impl DecisionStore {
    /// An empty, non-persisted store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Open `dir`, loading every project file in it, and persist every change back. A file that
    /// does not parse is moved aside to `<name>.corrupt` (never silently overwritten) and
    /// reported with `tracing::warn!`.
    pub fn at(dir: PathBuf) -> Self {
        let mut mem: BTreeMap<String, ProjectDecisions> = BTreeMap::new();
        let mut corrupt: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        if let Ok(read) = std::fs::read_dir(&dir) {
            let mut files: Vec<PathBuf> = read
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            files.sort();
            for path in files {
                let parsed = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| {
                        serde_json::from_str::<StoredFile>(&s).map_err(|e| e.to_string())
                    });
                match parsed {
                    Ok(file) => {
                        mem.insert(file.project_id, file.data);
                    }
                    Err(e) => {
                        let aside = path.with_extension("json.corrupt");
                        tracing::warn!(
                            file = %path.display(),
                            error = %e,
                            moved_to = %aside.display(),
                            "decision file did not parse; moving it aside"
                        );
                        let _ = std::fs::rename(&path, &aside);
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            corrupt.insert(stem.to_string());
                        }
                    }
                }
            }
        }
        Self {
            dir: Some(Arc::new(dir)),
            mem: Arc::new(Stamped::new(mem)),
            corrupt: Arc::new(corrupt),
        }
    }

    /// The file one project's decisions are persisted in, if the store is file-backed. Named by
    /// the same injective encoding the inspection store uses.
    pub fn file_for(&self, project_id: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| {
            d.join(format!(
                "{}.json",
                crate::inspections::file_stem(project_id)
            ))
        })
    }

    fn lock(&self) -> StampedGuard<'_, BTreeMap<String, ProjectDecisions>> {
        self.mem.lock()
    }

    /// The stamp of the store's last change, for the kept review ([`crate::kept_review`]).
    pub(crate) fn stamp(&self) -> Stamp {
        self.mem.stamp()
    }

    /// Every record of a project (revoked ones too), in the order they were written.
    pub fn list(&self, project_id: &str) -> Vec<Decision> {
        self.lock()
            .get(project_id)
            .map(|p| p.decisions.clone())
            .unwrap_or_default()
    }

    /// The records that have not been revoked, in the order they were written.
    pub fn active(&self, project_id: &str) -> Vec<Decision> {
        self.lock()
            .get(project_id)
            .map(|p| {
                p.decisions
                    .iter()
                    .filter(|d| d.is_active())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether the project has any record that is not revoked. The export request's own
    /// dispositions are ignored once it does.
    pub fn has_active_records(&self, project_id: &str) -> bool {
        self.lock()
            .get(project_id)
            .is_some_and(|p| p.decisions.iter().any(Decision::is_active))
    }

    /// When the draft migration ran for this project, if it has.
    pub fn migrated_from_draft_at(&self, project_id: &str) -> Option<String> {
        self.lock()
            .get(project_id)
            .and_then(|p| p.migrated_from_draft_at.clone())
    }

    /// Record one decision on one site. A site-scope Confirmed may carry no reason; every other
    /// decision needs one.
    pub fn record_site(
        &self,
        project_id: &str,
        req: &NewDecisionReq,
        ctx: DecisionCtx<'_>,
    ) -> Result<Decision, DecisionStoreError> {
        self.record_site_moved(project_id, req, None, ctx)
    }

    /// [`Self::record_site`] on a row of an inspection that has earlier ones. `moves` says which
    /// rows of those this row was and, for a decision made on an earlier inspection, which row it
    /// became. What is decided on them is asked in the same write: an earlier decision that waits
    /// on the row must be the one the request names (#798), and a decision on the row it became
    /// stands.
    pub fn record_site_moved(
        &self,
        project_id: &str,
        req: &NewDecisionReq,
        moves: Option<&Moves>,
        ctx: DecisionCtx<'_>,
    ) -> Result<Decision, DecisionStoreError> {
        let key = req.key.trim();
        if key.is_empty() {
            return Err(DecisionStoreError::KeyRequired);
        }
        if let DecisionState::MergedInto(target) = &req.state {
            if target.trim().is_empty() || target == key {
                return Err(DecisionStoreError::MergeTargetInvalid);
            }
        }
        // The review screen has always asked for a reason where the decision makes a claim
        // beyond the finding: accepting the risk, calling the tool wrong, merging. Confirming
        // and scheduling tech debt (now or later) disagree with nothing and need none.
        let needs_reason = matches!(
            req.state,
            DecisionState::Ignored
                | DecisionState::FalsePositive
                | DecisionState::MergedInto(_)
                | DecisionState::EngineRestored
        );
        if needs_reason && req.reason.trim().is_empty() {
            return Err(DecisionStoreError::ReasonRequired(
                "ignoring a finding, calling it a false positive, merging it or putting back a \
                 finding the engine threw out needs a reason",
            ));
        }
        // The earlier decision this one replaces (#798) stays in the file with its reason; the
        // link must name a record that is there and live, or the trail would point at nothing.
        let replaces = req
            .replaces
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_string);
        self.mutate(project_id, |pd| {
            // The answer to the first try was lost: this decision is the live one.
            let live = latest_on_row(&pd.decisions, key).filter(|d| is_this_decision(d, req));
            if let Some(there) = live {
                return Ok(there.clone());
            }
            if was_taken_back(&pd.decisions, req) {
                return Err(DecisionStoreError::TakenBackBefore);
            }
            if let Some(moves) = moves {
                moves.check_row(&pd.decisions, key, replaces.as_deref())?;
            }
            let stopped = || moves?.still_stopped(&pd.decisions).remove(key);
            let replaces = replaces.clone().or_else(stopped);
            // A decision never takes the place of one its sender has not seen (#1713). Saying
            // nothing about it is saying that none was seen.
            let seen = req.seen_decision.as_deref().unwrap_or_default();
            if let Some(now) = unseen_on(&pd.decisions, key, seen) {
                return Err(DecisionStoreError::DecisionChanged(vec![now]));
            }
            if let Some(earlier) = &replaces {
                if !pd
                    .decisions
                    .iter()
                    .any(|d| d.id == *earlier && d.is_active())
                {
                    return Err(DecisionStoreError::NotFound(earlier.clone()));
                }
            }
            let id = next_top_level_id(&pd.decisions);
            let decision = Decision {
                ruling_scope: stored_scope(req),
                id,
                key: key.to_string(),
                state: req.state.clone(),
                reason: req.reason.trim().to_string(),
                scope: Scope::Site,
                applies_to: Vec::new(),
                except: Vec::new(),
                inherited_from: None,
                decided_by: decider(&req.decided_by),
                // A change queued on one run and stored after a newer one still belongs to the
                // run (and the moment) it was decided on.
                decided_at: stamp_time(&req.decided_at, ctx.now),
                run_id: if req.run_id.trim().is_empty() {
                    ctx.run_id.to_string()
                } else {
                    req.run_id.trim().to_string()
                },
                engine_version: ctx.engine_version.to_string(),
                needed_me: req.needed_me,
                sample_verdict: req.sample_verdict.clone(),
                confirmed_by_client: None,
                kept_own: Vec::new(),
                replaces,
                revoked_at: None,
            };
            pd.decisions.push(decision.clone());
            Ok(decision)
        })
    }

    /// Record a decision at a tree node: the node record, and one per-site record for each of
    /// `members` (the node's site keys, sorted and distinct), each with `inherited_from`. A node
    /// decision needs a reason unless it is a Confirm. Returns the node record and how many
    /// per-site records it wrote.
    pub fn record_node(
        &self,
        project_id: &str,
        node_id: &str,
        members: &[String],
        req: &NewDecisionReq,
        ctx: DecisionCtx<'_>,
    ) -> Result<(Decision, usize), DecisionStoreError> {
        self.record_node_keeping(project_id, node_id, members, &[], req, ctx)
    }

    /// [`Self::record_node`], naming `kept_own`: the members the decision leaves alone because the
    /// reviewer decided them on the row itself. The route also lists them in `req.except`; the node
    /// record keeps the list so the reviewer can apply the decision to them later
    /// ([`Self::apply_to_kept`]).
    pub fn record_node_keeping(
        &self,
        project_id: &str,
        node_id: &str,
        members: &[String],
        kept_own: &[String],
        req: &NewDecisionReq,
        ctx: DecisionCtx<'_>,
    ) -> Result<(Decision, usize), DecisionStoreError> {
        self.record_node_replacing(
            project_id,
            node_id,
            members,
            kept_own,
            &Moves::default(),
            req,
            ctx,
        )
        .map(|w| (w.node, w.written))
    }

    /// [`Self::record_node_keeping`], with the `moves` of its members. A member whose earlier
    /// decision still waits as a stale one (a moved row) gets a per-site record that carries that
    /// decision's id as [`Decision::replaces`] (#798), so a group decision never retires a stale
    /// decision silently. Which ones wait is asked in the same write.
    ///
    /// Every row it writes must still have the decision the request says its screen showed
    /// (`seen_members`), checked in the same write (#1713): one row decided elsewhere since and
    /// nothing is written. A row that is left out keeps what it has, so it is not asked.
    #[allow(clippy::too_many_arguments)]
    pub fn record_node_replacing(
        &self,
        project_id: &str,
        node_id: &str,
        members: &[String],
        kept_own: &[String],
        moves: &Moves,
        req: &NewDecisionReq,
        ctx: DecisionCtx<'_>,
    ) -> Result<Written, DecisionStoreError> {
        if matches!(req.state, DecisionState::MergedInto(_)) {
            return Err(DecisionStoreError::NodeMerge);
        }
        // A group decision carries a reason (D9): a batch is the place a wrong call hides the most
        // rows, and the reason is what the reviewer can be held to. A Confirm hides none: its
        // reason is optional (the owner, 2026-12-28).
        if req.state.group_needs_reason() && req.reason.trim().is_empty() {
            return Err(DecisionStoreError::ReasonRequired(
                "a decision on a group needs a reason, unless it confirms the group",
            ));
        }
        // The members the decision leaves out: whatever the caller excepted (unticked outliers)
        // and the server's own list of held rows. Only real members count.
        let excepted: std::collections::HashSet<&str> =
            req.except.iter().map(String::as_str).collect();
        let covered: Vec<String> = members
            .iter()
            .filter(|m| !excepted.contains(m.as_str()))
            .cloned()
            .collect();
        let left_out: Vec<String> = members
            .iter()
            .filter(|m| excepted.contains(m.as_str()))
            .cloned()
            .collect();
        if covered.is_empty() {
            return Err(DecisionStoreError::EmptyNode(node_id.to_string()));
        }
        let decided_at = stamp_time(&req.decided_at, ctx.now);
        self.mutate(project_id, |pd| {
            if let Some(there) = written_before(&pd.decisions, node_id, req) {
                return Ok(there);
            }
            if was_taken_back(&pd.decisions, req) {
                return Err(DecisionStoreError::TakenBackBefore);
            }
            moves.check_linked(&pd.decisions)?;
            let stale = moves.waiting(&pd.decisions);
            let stopped = moves.still_stopped(&pd.decisions);
            seen::check_members(&pd.decisions, &covered, &stale, req)?;
            let id = next_top_level_id(&pd.decisions);
            let reason = req.reason.trim().to_string();
            let decided_by = decider(&req.decided_by);
            let node = Decision {
                ruling_scope: stored_scope(req),
                id: id.clone(),
                key: node_id.to_string(),
                state: req.state.clone(),
                reason: reason.clone(),
                scope: Scope::Node(node_id.to_string()),
                applies_to: covered.clone(),
                except: left_out.clone(),
                inherited_from: None,
                decided_by: decided_by.clone(),
                decided_at: decided_at.clone(),
                run_id: ctx.run_id.to_string(),
                engine_version: ctx.engine_version.to_string(),
                needed_me: None,
                sample_verdict: None,
                confirmed_by_client: None,
                revoked_at: None,
                kept_own: kept_own
                    .iter()
                    .filter(|k| left_out.contains(k))
                    .cloned()
                    .collect(),
                replaces: None,
            };
            pd.decisions.reserve(covered.len() + 1);
            pd.decisions.push(node.clone());
            let live: std::collections::HashSet<&str> = pd
                .decisions
                .iter()
                .filter(|d| d.is_active())
                .map(|d| d.id.as_str())
                .collect();
            // Only a link to a record that is there and live is written.
            let links: BTreeMap<&str, String> = covered
                .iter()
                .filter_map(|k| {
                    let earlier = stale.get(k).or_else(|| stopped.get(k))?;
                    live.contains(earlier.as_str())
                        .then(|| (k.as_str(), earlier.clone()))
                })
                .collect();
            let replaced = links.len();
            // One record per member, so every site holds the decision and its reason in the file.
            for (i, key) in covered.iter().enumerate() {
                pd.decisions.push(Decision {
                    ruling_scope: stored_scope(req),
                    id: format!("{id}.{i:05}"),
                    key: key.clone(),
                    state: req.state.clone(),
                    reason: reason.clone(),
                    scope: Scope::Site,
                    applies_to: Vec::new(),
                    except: Vec::new(),
                    inherited_from: Some(id.clone()),
                    decided_by: decided_by.clone(),
                    decided_at: decided_at.clone(),
                    run_id: ctx.run_id.to_string(),
                    engine_version: ctx.engine_version.to_string(),
                    needed_me: None,
                    sample_verdict: None,
                    confirmed_by_client: None,
                    kept_own: Vec::new(),
                    replaces: links.get(key.as_str()).cloned(),
                    revoked_at: None,
                });
            }
            Ok(Written {
                node,
                written: covered.len(),
                replaced,
            })
        })
    }

    /// The explicit action a group decision offers for the rows it left alone because the
    /// reviewer had decided them on the row itself: apply the group decision to them too. Each
    /// such row (still carrying its own decision) gets a per-site record like any covered member,
    /// with [`Decision::replaces`] naming the record it replaced, so the trail shows per row what
    /// the group decision changed. The row's own record stays in the file. The node record's
    /// `applies_to`, `except` and `kept_own` follow. Returns the updated node record and how many
    /// rows it applied to; a decision with nothing left to apply to answers zero.
    ///
    /// `seen` is the own decision each row had in the offer the reviewer pressed. A row that has
    /// another one now was decided elsewhere since: nothing is written (#1713). A row that is not
    /// in `seen` was not offered and is left alone.
    pub fn apply_to_kept(
        &self,
        project_id: &str,
        decision_id: &str,
        allowed: &std::collections::HashSet<String>,
        seen: &[KeptRow],
        ctx: DecisionCtx<'_>,
    ) -> Result<(Decision, usize), DecisionStoreError> {
        self.mutate(project_id, |pd| {
            let Some(at) = pd
                .decisions
                .iter()
                .position(|d| d.id == decision_id && d.is_active() && d.is_node_record())
            else {
                return Err(DecisionStoreError::NotFound(decision_id.to_string()));
            };
            let node = pd.decisions[at].clone();
            seen::check_kept(&pd.decisions, &node, seen)?;
            // The rows apply would still change: still decided alone, with the own record the
            // group decision found, not merged, and not held for another reason (`allowed`, from
            // the same hold check the decision route made).
            let keys: Vec<(String, String)> = {
                let live = camerata_api_types::decisions::live_by_key(&pd.decisions);
                camerata_api_types::decisions::kept_own_applicable(&pd.decisions, &node)
                    .into_iter()
                    .filter(|k| allowed.contains(k) && seen.iter().any(|s| s.key == *k))
                    .filter_map(|k| {
                        let own_id = live.get(k.as_str())?.last()?.id.clone();
                        Some((k, own_id))
                    })
                    .collect()
            };
            let already = pd
                .decisions
                .iter()
                .filter(|d| {
                    d.inherited_from.as_deref() == Some(decision_id) && d.replaces.is_some()
                })
                .count();
            let mut applied: Vec<String> = Vec::new();
            for (key, own_id) in keys {
                pd.decisions.push(Decision {
                    ruling_scope: node.ruling_scope,
                    id: format!("{decision_id}.own.{:05}", already + applied.len()),
                    key: key.clone(),
                    state: node.state.clone(),
                    reason: node.reason.clone(),
                    scope: Scope::Site,
                    applies_to: Vec::new(),
                    except: Vec::new(),
                    inherited_from: Some(decision_id.to_string()),
                    decided_by: node.decided_by.clone(),
                    decided_at: ctx.now.to_string(),
                    run_id: ctx.run_id.to_string(),
                    engine_version: ctx.engine_version.to_string(),
                    needed_me: None,
                    sample_verdict: None,
                    confirmed_by_client: None,
                    revoked_at: None,
                    kept_own: Vec::new(),
                    replaces: Some(own_id),
                });
                applied.push(key);
            }
            let record = &mut pd.decisions[at];
            record.applies_to.extend(applied.iter().cloned());
            record.except.retain(|k| !applied.contains(k));
            record.kept_own.retain(|k| !applied.contains(k));
            Ok((record.clone(), applied.len()))
        })
    }

    /// Revoke a decision: stamp `revoked_at` on it, and on a node decision on every per-site
    /// record it wrote. Nothing is deleted. Returns the ids revoked. A per-site record written
    /// by a group decision CAN be revoked alone: that is the reviewer undoing one site of a
    /// batch, and it leaves the node decision and the other sites as they were.
    pub fn revoke(
        &self,
        project_id: &str,
        decision_id: &str,
        now: &str,
    ) -> Result<Vec<String>, DecisionStoreError> {
        self.mutate(project_id, |pd| {
            let Some(target) = pd.decisions.iter().find(|d| d.id == decision_id) else {
                return Err(DecisionStoreError::NotFound(decision_id.to_string()));
            };
            if target.revoked_at.is_some() {
                return Err(DecisionStoreError::AlreadyTakenBack(row_now(
                    &pd.decisions,
                    &target.key,
                )));
            }
            let mut revoked = Vec::new();
            for d in pd.decisions.iter_mut().filter(|d| {
                d.revoked_at.is_none()
                    && (d.id == decision_id || d.inherited_from.as_deref() == Some(decision_id))
            }) {
                d.revoked_at = Some(now.to_string());
                revoked.push(d.id.clone());
            }
            Ok(revoked)
        })
    }

    /// Take the whole row of `decision_id` back to Unresolved: that record and every earlier one
    /// of its row, on that row only, in one write. Only while the record is the one in force
    /// there. Decided or taken back elsewhere since, the row keeps what it has now (#1713). A
    /// finding the reviewer put back after the engine threw it out stays put back: that is no
    /// decision. Returns the ids revoked.
    pub fn revoke_row(
        &self,
        project_id: &str,
        decision_id: &str,
        now: &str,
    ) -> Result<Vec<String>, DecisionStoreError> {
        self.mutate(project_id, |pd| {
            let Some(target) = pd.decisions.iter().find(|d| d.id == decision_id) else {
                return Err(DecisionStoreError::NotFound(decision_id.to_string()));
            };
            let key = target.key.clone();
            if let Some(changed) = unseen_on(&pd.decisions, &key, decision_id) {
                return Err(DecisionStoreError::DecisionChanged(vec![changed]));
            }
            let mut revoked = Vec::new();
            let of_row = |d: &&mut Decision| d.is_active() && !d.is_node_record() && d.key == key;
            for d in pd.decisions.iter_mut().rev().filter(of_row) {
                if d.state == DecisionState::EngineRestored {
                    break;
                }
                d.revoked_at = Some(now.to_string());
                revoked.push(d.id.clone());
            }
            Ok(revoked)
        })
    }

    /// The rows of the records `revoked` that have a decision made after them: what an undo of
    /// those records left standing.
    pub fn decided_since(&self, project_id: &str, revoked: &[String]) -> Vec<RowNow> {
        seen::decided_since(&self.list(project_id), revoked)
    }

    /// The record of the group decision `req` itself, when the store has it: the request came a
    /// second time because the answer to the first was lost.
    pub(crate) fn node_written_before(
        &self,
        project_id: &str,
        node_id: &str,
        req: &NewDecisionReq,
    ) -> Option<Written> {
        let guard = self.lock();
        written_before(&guard.get(project_id)?.decisions, node_id, req)
    }

    /// Whether the store has `req` itself, a decision on a row or a group, as taken back.
    pub(crate) fn was_taken_back(&self, project_id: &str, req: &NewDecisionReq) -> bool {
        let guard = self.lock();
        guard
            .get(project_id)
            .is_some_and(|pd| was_taken_back(&pd.decisions, req))
    }

    /// Whether the store knows the decision `req` on the row `key` already: it is the one in force
    /// there, or it was taken back.
    pub(crate) fn has_seen_request(
        &self,
        project_id: &str,
        key: &str,
        req: &NewDecisionReq,
    ) -> bool {
        let guard = self.lock();
        guard.get(project_id).is_some_and(|pd| {
            latest_on_row(&pd.decisions, key).is_some_and(|d| is_this_decision(d, req))
                || was_taken_back(&pd.decisions, req)
        })
    }

    /// The row `key` as it is now, when the decision on it is not the one that the sender of `req`
    /// saw there.
    pub(crate) fn unseen_row(
        &self,
        project_id: &str,
        key: &str,
        req: &NewDecisionReq,
    ) -> Option<RowNow> {
        let guard = self.lock();
        let pd = guard.get(project_id)?;
        unseen_on(
            &pd.decisions,
            key,
            req.seen_decision.as_deref().unwrap_or_default(),
        )
    }

    /// The rows an apply of the group decision `node` to its kept rows would still change, with
    /// the decision each has: what the offer sends back.
    pub(crate) fn kept_rows(&self, project_id: &str, node: &Decision) -> Vec<KeptRow> {
        let guard = self.lock();
        let of = guard.get(project_id);
        of.map_or_else(Vec::new, |pd| seen::kept_rows(&pd.decisions, node))
    }

    /// Record that the client acknowledged an Ignored decision after delivery (design 5.4):
    /// stamp `confirmed_by_client` on it and, for a node decision, on every per-site record it
    /// wrote. Nothing else about the record changes. Returns the record and how many further
    /// records were acknowledged with it.
    pub fn ack_client(
        &self,
        project_id: &str,
        decision_id: &str,
        ack: ClientAck,
    ) -> Result<(Decision, usize), DecisionStoreError> {
        if ack.by.trim().is_empty() {
            return Err(DecisionStoreError::AckNeedsWho);
        }
        self.mutate(project_id, |pd| {
            let Some(target) = pd.decisions.iter().find(|d| d.id == decision_id) else {
                return Err(DecisionStoreError::NotFound(decision_id.to_string()));
            };
            if target.revoked_at.is_some() {
                return Err(DecisionStoreError::AlreadyRevoked(decision_id.to_string()));
            }
            if target.state != DecisionState::Ignored {
                return Err(DecisionStoreError::AckNeedsIgnored(decision_id.to_string()));
            }
            if target.confirmed_by_client.is_some() {
                return Err(DecisionStoreError::AlreadyAcknowledged(
                    decision_id.to_string(),
                ));
            }
            let ack = ClientAck {
                by: ack.by.trim().to_string(),
                at: ack.at,
                note: ack.note.trim().to_string(),
            };
            let mut also = 0;
            let mut out = None;
            for d in pd.decisions.iter_mut().filter(|d| {
                d.revoked_at.is_none()
                    && d.confirmed_by_client.is_none()
                    && (d.id == decision_id || d.inherited_from.as_deref() == Some(decision_id))
            }) {
                d.confirmed_by_client = Some(ack.clone());
                if d.id == decision_id {
                    out = Some(d.clone());
                } else {
                    also += 1;
                }
            }
            match out {
                Some(d) => Ok((d, also)),
                None => Err(DecisionStoreError::NotFound(decision_id.to_string())),
            }
        })
    }

    /// Set whether the reviewer needed to see an escalated site, on the decision record itself
    /// (spec section 6). Only the flag changes: the ruling, its reason and time, and a client's
    /// acknowledgement stay as they were, which re-posting the decision would not keep. A group
    /// decision has no such flag, and a revoked record is not changed.
    pub fn set_needed_me(
        &self,
        project_id: &str,
        decision_id: &str,
        needed_me: bool,
    ) -> Result<Decision, DecisionStoreError> {
        self.mutate(project_id, |pd| {
            let Some(target) = pd.decisions.iter_mut().find(|d| d.id == decision_id) else {
                return Err(DecisionStoreError::NotFound(decision_id.to_string()));
            };
            if target.revoked_at.is_some() {
                return Err(DecisionStoreError::AlreadyRevoked(decision_id.to_string()));
            }
            if target.is_node_record() {
                return Err(DecisionStoreError::NeededMeNeedsSite(
                    decision_id.to_string(),
                ));
            }
            target.needed_me = Some(needed_me);
            Ok(target.clone())
        })
    }

    /// Every ruling on a standard of a project (withdrawn ones too), in the order written.
    pub fn standards(
        &self,
        project_id: &str,
    ) -> Vec<camerata_api_types::decisions::StandardRuling> {
        self.lock()
            .get(project_id)
            .map(|p| p.standards.clone())
            .unwrap_or_default()
    }

    /// Record the reviewer's ruling on the standard of one rule. A new ruling for the same
    /// (repo, rule, inspection) withdraws the earlier one. Option validity is the caller's check
    /// (it holds the report).
    pub fn record_standard(
        &self,
        project_id: &str,
        req: &camerata_api_types::decisions::PostStandardReq,
        decided_by: &str,
        ctx: DecisionCtx<'_>,
    ) -> Result<camerata_api_types::decisions::StandardRuling, DecisionStoreError> {
        self.mutate(project_id, |pd| {
            let on_this = |r: &camerata_api_types::decisions::StandardRuling| {
                r.is_active()
                    && r.repo == req.repo
                    && r.rule_id.eq_ignore_ascii_case(&req.rule_id)
                    && r.run_id == ctx.run_id
            };
            let in_force = pd.standards.iter().rev().find(|r| on_this(r));
            if in_force.map(|r| &r.id) != req.seen_ruling.as_ref().filter(|s| !s.is_empty()) {
                return match in_force {
                    // The same word twice, an answer that was lost for example.
                    Some(r) if r.choice == req.choice && r.reason == req.reason.trim() => {
                        Ok(r.clone())
                    }
                    _ => Err(DecisionStoreError::RulingChanged),
                };
            }
            for earlier in pd.standards.iter_mut().filter(|r| on_this(r)) {
                earlier.revoked_at = Some(ctx.now.to_string());
            }
            let ruling = camerata_api_types::decisions::StandardRuling {
                id: format!("std-{:06}", pd.standards.len() + 1),
                repo: req.repo.clone(),
                rule_id: req.rule_id.to_ascii_uppercase(),
                choice: req.choice.clone(),
                reason: req.reason.trim().to_string(),
                decided_by: decider(decided_by),
                decided_at: ctx.now.to_string(),
                run_id: ctx.run_id.to_string(),
                engine_version: ctx.engine_version.to_string(),
                revoked_at: None,
            };
            pd.standards.push(ruling.clone());
            Ok(ruling)
        })
    }

    /// Withdraw a ruling. The record stays, marked.
    pub fn revoke_standard(
        &self,
        project_id: &str,
        ruling_id: &str,
        now: &str,
    ) -> Result<camerata_api_types::decisions::StandardRuling, DecisionStoreError> {
        self.mutate(project_id, |pd| {
            let Some(target) = pd.standards.iter_mut().find(|r| r.id == ruling_id) else {
                return Err(DecisionStoreError::NotFound(ruling_id.to_string()));
            };
            if target.revoked_at.is_some() {
                return Err(DecisionStoreError::AlreadyRevoked(ruling_id.to_string()));
            }
            target.revoked_at = Some(now.to_string());
            Ok(target.clone())
        })
    }

    /// Write the records a draft migration produced and remember that it has run. Nothing is
    /// written, and `None` returned, when the project was migrated before. Otherwise the keys
    /// written: a row that was decided since the draft was saved keeps that decision (#1713).
    pub fn record_migration(
        &self,
        project_id: &str,
        records: Vec<Decision>,
        now: &str,
    ) -> Result<Option<Vec<String>>, DecisionStoreError> {
        self.mutate(project_id, |pd| {
            if pd.migrated_from_draft_at.is_some() {
                return Ok(None);
            }
            // The draft is older than whatever was decided on the row since: that stands.
            let records: Vec<Decision> = records
                .into_iter()
                .filter(|r| latest_on_row(&pd.decisions, &r.key).is_none())
                .collect();
            let written = records.iter().map(|r| r.key.clone()).collect();
            pd.decisions.reserve(records.len());
            let first = top_level_count(&pd.decisions) + 1;
            for (i, mut record) in records.into_iter().enumerate() {
                record.id = format!("dec-{:06}", first + i);
                pd.decisions.push(record);
            }
            pd.migrated_from_draft_at = Some(now.to_string());
            Ok(Some(written))
        })
    }

    /// Run `change` on a copy of the project's data, persist the copy, and only then make it the
    /// mirror. A failure to persist leaves the mirror untouched.
    fn mutate<T>(
        &self,
        project_id: &str,
        change: impl FnOnce(&mut ProjectDecisions) -> Result<T, DecisionStoreError>,
    ) -> Result<T, DecisionStoreError> {
        if self.is_corrupt(project_id) {
            return Err(DecisionStoreError::Corrupt);
        }
        let mut guard = self.lock();
        let mut working = guard.get(project_id).cloned().unwrap_or_default();
        let out = change(&mut working)?;
        self.persist_locked(project_id, &working)?;
        guard.insert(project_id.to_string(), working);
        Ok(out)
    }

    /// Write one project's data atomically while the caller holds the lock.
    ///
    /// TODO(append-only log): this rewrites the project's whole file, and `mutate` clones it,
    /// on every write. A node decision is one write, so it is acceptable now; at tens of
    /// thousands of records, move to an append-only log (one line per record, compacted on
    /// open) so a single-site ruling costs one line, not the file.
    fn persist_locked(
        &self,
        project_id: &str,
        data: &ProjectDecisions,
    ) -> Result<(), std::io::Error> {
        let (Some(dir), Some(path)) = (self.dir.as_ref(), self.file_for(project_id)) else {
            return Ok(());
        };
        std::fs::create_dir_all(dir.as_path())?;
        let json = serde_json::to_vec(&StoredFileRef {
            project_id,
            data: &ProjectDecisions {
                version: FILE_VERSION,
                ..data.clone()
            },
        })
        .map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)
    }

    /// Whether this project's decision file was damaged when the store opened.
    pub fn is_corrupt(&self, project_id: &str) -> bool {
        self.corrupt
            .contains(&crate::inspections::file_stem(project_id))
    }

    /// The directory the store persists into, if any.
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref().map(PathBuf::as_path)
    }

    /// Drop everything held IN MEMORY for `project_id` (the file is removed by the caller). Used
    /// when a project and all its data are deleted, so nothing is served or written back after.
    pub fn forget_project(&self, project_id: &str) {
        self.lock().remove(project_id);
    }
}

/// The on-disk form: the project id is inside the file because the file name is an encoding.
#[derive(Deserialize)]
struct StoredFile {
    project_id: String,
    #[serde(flatten)]
    data: ProjectDecisions,
}

#[derive(Serialize)]
struct StoredFileRef<'a> {
    project_id: &'a str,
    #[serde(flatten)]
    data: &'a ProjectDecisions,
}

/// The site keys a batch decision never covers: rows held for a ruling of their own. A row is
/// held when its quoted evidence could not be verified, when its text is junk (M4), when it was
/// split out of a ruled-out problem, when it was merged into another site, or when the reviewer put it back after the engine threw it out and
/// has not ruled on it since (A12 item 2).
///
/// Every hold reason a batch decision respects lives in this function, and a new kind of hold is
/// added here and nowhere else. Callers do not read it on the raw report: the one hold function
/// ([`crate::release_gate::holds::hold_set`]) calls it on the sealed, overlaid report and unions
/// the rows the release gate refuses, so a screen and the gate cannot disagree. The Engine
/// Check's pending No (a wrong finding held until a correction or a decision is recorded, design
/// A2b) is [`engine_check_holds`].
pub fn held_keys(
    rows: &[crate::onboard::Finding],
    active: &[Decision],
    engine_check: &crate::engine_check::EngineCheckEvidence,
) -> std::collections::HashSet<String> {
    let mut held: std::collections::HashSet<String> = rows
        .iter()
        .filter(|f| {
            f.captures
                .contains_key(crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE)
                || f.captures
                    .contains_key(crate::junk_finding::JUNK_CONTENT_CAPTURE)
                // Split out of a ruled-out problem: it needs a ruling of its own.
                || f.captures
                    .contains_key(crate::report_export::unfold::UNFOLDED_FROM_CAPTURE)
        })
        .map(|f| f.site_key.clone())
        .collect();
    held.extend(
        effective_by_key(active)
            .into_iter()
            .filter(|(_, d)| matches!(d.state, DecisionState::MergedInto(_)))
            .map(|(k, _)| k.to_string()),
    );
    // Put back by the reviewer and not ruled on since.
    held.extend(
        camerata_api_types::decisions::restored_undecided_keys(active)
            .into_iter()
            .map(str::to_string),
    );
    held.extend(engine_check_holds(active, engine_check));
    held
}

/// The rows the Engine Check's pending No holds from the client export: the sites with a No
/// verdict and no correction ([`crate::engine_check::uncorrected_keys`]), read from the evidence
/// the caller took from the Engine Check store ([`crate::engine_check::EngineCheckStore::evidence_for`]).
/// Evidence that was not recorded holds nothing, and an unreadable store lists no site: the
/// release gate refuses that on its own, naming the file
/// ([`crate::release_gate::engine_check::problems`]).
fn engine_check_holds(
    active: &[Decision],
    engine_check: &crate::engine_check::EngineCheckEvidence,
) -> Vec<String> {
    engine_check.uncorrected(active)
}

/// The keys of the findings the reviewer put back after the engine threw them out, for the
/// throw-out steps to skip ([`crate::engine_discard::RestoredKeys`]).
pub fn restored_keys_of(records: &[Decision]) -> crate::engine_discard::RestoredKeys {
    crate::engine_discard::RestoredKeys::from_keys(camerata_api_types::decisions::restored_keys(
        records,
    ))
}

/// The time a queued change was decided at when it is a real RFC3339 time, otherwise `now`.
fn stamp_time(decided_at: &str, now: &str) -> String {
    let t = decided_at.trim();
    if !t.is_empty() && chrono::DateTime::parse_from_rfc3339(t).is_ok() {
        t.to_string()
    } else {
        now.to_string()
    }
}

/// What a new record stores as its ruling scope: for a closing state the one the request named,
/// `this_rule` when it named none; `None` for every other state (the field means nothing there).
fn stored_scope(req: &NewDecisionReq) -> Option<camerata_api_types::decisions::RulingScope> {
    use camerata_api_types::decisions::RulingScope;
    req.state
        .is_closing()
        .then(|| req.ruling_scope.unwrap_or(RulingScope::ThisRule))
}

fn decider(by: &str) -> String {
    let by = by.trim();
    if by.is_empty() {
        DEFAULT_DECIDER.to_string()
    } else {
        by.to_string()
    }
}

/// `dec-000001`, `dec-000002`, ...: one more than the number of records that were not written by
/// a group decision. Records are never deleted, so an id is never reused.
fn next_top_level_id(decisions: &[Decision]) -> String {
    format!("dec-{:06}", top_level_count(decisions) + 1)
}

fn top_level_count(decisions: &[Decision]) -> usize {
    decisions
        .iter()
        .filter(|d| d.inherited_from.is_none())
        .count()
}
