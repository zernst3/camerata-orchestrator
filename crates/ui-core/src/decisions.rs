//! The review UI's side of the server-side decision store (review-tree design 3.5 and 3.6):
//! pure conversions between the triage table's dispositions and the shared decision types.
//!
//! The onboarding draft used to hold the reviewer's dispositions. They now live on the server;
//! the draft's copy is migrated once and then blanked. Until the review tree screen reads the
//! decisions directly, the triage table still works from a `key -> Disposition` map, and this
//! module builds that map from the stored decisions and builds the migration request from an old
//! draft's map.
//!
//! # The write-through bridge
//!
//! Every change the current review screen makes to its map must reach the store as it happens
//! ([`DecisionBridge`]): a changed or new disposition posts a site decision; a return to
//! Unresolved (undo, revert) revokes the site's live records. The bridge only PLANS: it compares
//! the map with what the store is known to hold and names the requests to make. The caller
//! performs them and reports each result back. A request that fails is not acknowledged, so the
//! change is still pending: [`DecisionBridge::pending`] is exactly what the draft must keep
//! (an Unresolved entry means "revoke"), and on the next load [`overlay_pending`] puts it back
//! over what the store holds, so the same plan is made again. No I/O here.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::decisions::{
    effective_by_key, live_by_key, Decision, DecisionState, DraftDisposition, MigrateDraftReq,
    MigrationOutcome, NewDecisionReq, Scope, SiteStanding, UnsyncedChange, UnsyncedKind,
};

use crate::triage::{Disposition, TechDebtBucket, TriageState};

mod unanswered;
pub(crate) use unanswered::settle;
pub use unanswered::{Sent, Unanswered};

/// The triage-table disposition a stored decision means. A merge has no triage state of its own
/// (the merge screen is a later work order), so it maps to none.
pub fn disposition_of(d: &Decision) -> Option<Disposition> {
    disposition_for(&d.state, &d.reason)
}

/// The disposition a request for a plain decision on one row asks for. `None` for any other: a
/// group's, a merge, a row put back, or one that also answers a question about the engine.
pub fn asked_for(req: &NewDecisionReq) -> Option<Disposition> {
    let plain = req.scope == Scope::Site && req.needed_me.is_none() && req.sample_verdict.is_none();
    plain
        .then(|| disposition_for(&req.state, req.reason.trim()))
        .flatten()
}

fn disposition_for(state: &DecisionState, reason: &str) -> Option<Disposition> {
    let (state, bucket) = match state {
        DecisionState::Confirmed => (TriageState::Confirmed, TechDebtBucket::Later),
        DecisionState::Ignored => (TriageState::Ignored, TechDebtBucket::Later),
        DecisionState::FalsePositive => (TriageState::FalsePositive, TechDebtBucket::Later),
        DecisionState::TechDebtNow => (TriageState::TechDebt, TechDebtBucket::Now),
        DecisionState::TechDebtLater => (TriageState::TechDebt, TechDebtBucket::Later),
        DecisionState::MergedInto(_) | DecisionState::EngineRestored => return None,
    };
    Some(Disposition {
        state,
        reason: reason.to_string(),
        bucket,
    })
}

/// The `key -> Disposition` map the triage table shows, from the project's stored decisions
/// (every record, revoked ones included: the effective decision of each site is worked out
/// here the way the server works it out).
pub fn dispositions_from_decisions(decisions: &[Decision]) -> HashMap<String, Disposition> {
    effective_by_key(decisions)
        .into_iter()
        .filter_map(|(key, d)| disposition_of(d).map(|disp| (key.to_string(), disp)))
        .collect()
}

/// The migration request for an old draft's dispositions, or `None` when the draft held none.
/// An entry still Unresolved is a decision nobody made and is left out.
pub fn migration_request(dispositions: &HashMap<String, Disposition>) -> Option<MigrateDraftReq> {
    let carried: BTreeMap<String, DraftDisposition> = dispositions
        .iter()
        .filter(|(_, d)| d.state.is_decided())
        .map(|(key, d)| {
            (
                key.clone(),
                DraftDisposition {
                    state: wire_name(&d.state),
                    reason: d.reason.clone(),
                    bucket: wire_name(&d.bucket),
                    decided_at: String::new(),
                },
            )
        })
        .collect();
    if carried.is_empty() {
        None
    } else {
        Some(MigrateDraftReq {
            migrated_from_draft: true,
            dispositions: carried,
        })
    }
}

/// The dispositions a migration produced, by current site key, as the triage table holds them.
/// An entry whose state this build does not know is left out.
pub fn dispositions_from_migration(outcome: &MigrationOutcome) -> HashMap<String, Disposition> {
    outcome
        .dispositions
        .iter()
        .filter_map(|(key, d)| {
            let state: TriageState = from_wire_name(&d.state)?;
            let bucket: TechDebtBucket = from_wire_name(&d.bucket).unwrap_or(TechDebtBucket::Later);
            Some((
                key.clone(),
                Disposition {
                    state,
                    reason: d.reason.clone(),
                    bucket,
                },
            ))
        })
        .collect()
}

/// The name serde writes for a unit variant, which is what the draft was saved with.
fn wire_name<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn from_wire_name<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(name.to_string())).ok()
}

/// The decision state a triage-table disposition means; `None` for Unresolved.
pub fn state_of(d: &Disposition) -> Option<DecisionState> {
    match d.state {
        TriageState::Unresolved => None,
        TriageState::Confirmed => Some(DecisionState::Confirmed),
        TriageState::Ignored => Some(DecisionState::Ignored),
        TriageState::FalsePositive => Some(DecisionState::FalsePositive),
        // A merge needs its target site, which the merge route takes; the table's write-through
        // never posts one.
        TriageState::MergedInto => None,
        TriageState::TechDebt => Some(match d.bucket {
            TechDebtBucket::Now => DecisionState::TechDebtNow,
            TechDebtBucket::Later => DecisionState::TechDebtLater,
        }),
    }
}

/// Whether the store would hold the same for both: it keeps a bucket for tech debt only, and a
/// reason without the space around it.
fn stored_alike(a: &Disposition, b: &Disposition) -> bool {
    a == b
        || state_of(a).is_some_and(|state| Some(state) == state_of(b))
            && a.reason.trim() == b.reason.trim()
}

/// One request the bridge wants made.
#[derive(Debug, Clone, PartialEq)]
pub enum BridgeOp {
    /// `POST .../decisions` with a site-scope decision for `key`.
    Post {
        key: String,
        disposition: Disposition,
        request: Box<NewDecisionReq>,
    },
    /// `POST .../decisions/:id/revoke` for each of the site's live records.
    Revoke {
        key: String,
        decision_ids: Vec<String>,
    },
}

/// What the store is known to hold for one site.
#[derive(Debug, Clone)]
struct Synced {
    disposition: Disposition,
    /// The live records of the site an undo revokes, oldest first: a later ruling does not remove
    /// the earlier ones, so it is all of them since the last merge or restore, which the table
    /// does not show and an undo leaves alone. Empty when the state is only a snapshot from the
    /// last time the store was reachable.
    ids: Vec<String>,
}

/// How far the screen can trust what it shows of the stored decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Availability {
    /// The store was read this session; the screen shows its decisions.
    Live,
    /// The store could not be reached; the screen shows the decisions as of the last time it
    /// could, with the changes made since over them. Changes are queued.
    LastKnown,
    /// The store could not be reached and there is no earlier state to show. The decision state
    /// is UNKNOWN: it must never be drawn as Unresolved.
    #[default]
    Unknown,
}

/// When and on which inspection a queued change was decided.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    /// The inspection (entry id) the screen was showing; blank when it was not known.
    pub run_id: String,
    /// RFC3339 time of the decision.
    pub at: String,
    /// The live decision the screen showed on the row when this one was made (its id), blank for
    /// none. The store refuses the change when another one is live by the time it arrives. `None`
    /// in a draft saved before this was kept: not checked.
    #[serde(default)]
    pub seen: Option<String>,
    /// The stale decision the screen showed waiting on the row (#798): the new one replaces it,
    /// and the store refuses the change when another one waits there by then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// How severe the screen showed the row, when it said so: the store refuses the change when the
    /// row is critical or high by then and was not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_severity: Option<String>,
    /// For the undo of a decision that waited: the record that was on the row before it, which the
    /// row did not count. It stays, with those before it, when the store turns out to have the
    /// decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaves: Option<String>,
}

impl Stamp {
    /// For a change nobody noted the moment of.
    fn unknown() -> Self {
        Self {
            run_id: String::new(),
            at: String::new(),
            seen: None,
            seen_severity: None,
            replaces: None,
            leaves: None,
        }
    }
}

/// What the draft keeps of the write-through queue: the changes the store does not hold, the
/// store's state as last read, and when each queued change was decided.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DraftQueue {
    /// A decided entry is a change to store; an Unresolved entry is an undo to revoke.
    pub pending: HashMap<String, Disposition>,
    /// The stored decisions as of the last time the store was read. `None`: never read.
    pub last_known: Option<HashMap<String, Disposition>>,
    pub stamps: HashMap<String, Stamp>,
    /// The requests nobody knows the outcome of, by row, the one that is out included.
    pub unanswered: HashMap<String, Vec<Unanswered>>,
    /// The requests that wait as they were sent, in their order.
    pub asks: Vec<crate::decision_queue::WaitingAsk>,
}

/// What the reviewer reads when the server says no to an undo: unlike a decision, there is one in
/// the store, and it counts. When the row was decided or taken back elsewhere, the server's own
/// words say what stands on it now.
pub fn undo_refused(why: &str) -> String {
    use camerata_api_types::decisions::{is_already_taken_back, is_decision_changed};
    if is_decision_changed(why) || is_already_taken_back(why) {
        return format!("Nothing was undone. {why}");
    }
    format!(
        "The undo was refused: {}. The earlier decision still stands, also in an export.",
        why.trim_end_matches('.')
    )
}

/// A queued change the store refused. Never dropped: it stays pending and is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub key: String,
    /// The site in words (`path:line`).
    pub site: String,
    pub reason: String,
    /// The refused change was an undo.
    pub undo: bool,
}

impl Refusal {
    /// The error the reviewer reads, naming the site and the reason.
    pub fn text(&self) -> String {
        if self.undo {
            return format!("{}: {}", self.site, undo_refused(&self.reason));
        }
        format!(
            "Your decision on {} was not stored: {}. It stays in your saved review and is not \
             included in an export until it is stored.",
            self.site,
            self.reason.trim_end_matches('.')
        )
    }
}

#[derive(Debug, Clone)]
struct RefusedAt {
    /// The disposition that was refused; `None` for an undo.
    wanted: Option<Disposition>,
    site: String,
    reason: String,
    /// There was no inspection to decide on yet: the next read of the store asks again.
    until_read: bool,
}

/// Plans the requests that keep the store equal to the review screen's map. See the module docs.
#[derive(Debug, Clone, Default)]
pub struct DecisionBridge {
    synced: HashMap<String, Synced>,
    /// Every live record of each row, whatever it says (a merge too), in the order of the store:
    /// the last one is what the screen has seen. `None` while the store has never been read.
    live: Option<HashMap<String, Vec<String>>>,
    /// Every record ever read or stored on each row, revoked ones too.
    known: HashMap<String, Vec<String>>,
    /// See [`DraftQueue::unanswered`].
    unanswered: HashMap<String, Vec<Unanswered>>,
    /// Changes the store refused because the row was decided again elsewhere. The newer decision
    /// stands, so they are not asked for again and not kept.
    given_up: HashMap<String, Disposition>,
    availability: Availability,
    /// The queue as loaded, kept verbatim while the state is Unknown so the draft never loses it.
    held: Option<DraftQueue>,
    stamps: HashMap<String, (Disposition, Stamp)>,
    refused: HashMap<String, RefusedAt>,
    /// The last record this queue itself stored on each row. A decision of another window is
    /// never among them.
    own: HashMap<String, String>,
    run_id: String,
    /// The stale decision waiting on a moved row, by the row's key, as the store was last read.
    stale: HashMap<String, String>,
    /// The old draft's entries waiting for a migration the server cannot run yet (no scan rows).
    /// They are under untranslated keys: never planned as requests, never shown as refusals, kept
    /// in the draft verbatim until a migration succeeds.
    held_legacy: DraftQueue,
}

impl DecisionBridge {
    /// A bridge for a store holding `decisions` (all records, revoked ones included). A site
    /// whose live decision the table cannot show (a merge) is left alone: the bridge never posts
    /// over it or revokes it unless the screen sets a disposition for that site.
    pub fn from_decisions(decisions: &[Decision]) -> Self {
        let on_rows = live_by_key(decisions);
        let synced = on_rows
            .iter()
            .filter_map(|(key, records)| {
                let disposition = disposition_of(records.last()?)?;
                let shown = records
                    .iter()
                    .rposition(|d| disposition_of(d).is_none())
                    .map_or(0, |hidden| hidden + 1);
                Some((
                    (*key).to_string(),
                    Synced {
                        disposition,
                        ids: ids_of(&records[shown..]),
                    },
                ))
            })
            .collect();
        let mut known: HashMap<String, Vec<String>> = HashMap::new();
        for d in decisions.iter().filter(|d| !d.is_node_record()) {
            known.entry(d.key.clone()).or_default().push(d.id.clone());
        }
        Self {
            synced,
            live: Some(
                on_rows
                    .iter()
                    .map(|(key, records)| ((*key).to_string(), ids_of(records)))
                    .collect(),
            ),
            known,
            availability: Availability::Live,
            ..Self::default()
        }
    }

    /// A bridge for a store that could not be reached, over the state it was last read in. The
    /// queued changes are kept; none can be sent.
    pub fn from_last_known(last_known: &HashMap<String, Disposition>, queue: &DraftQueue) -> Self {
        let mut bridge = Self {
            synced: last_known
                .iter()
                .map(|(k, d)| {
                    (
                        k.clone(),
                        Synced {
                            disposition: d.clone(),
                            ids: Vec::new(),
                        },
                    )
                })
                .collect(),
            availability: Availability::LastKnown,
            unanswered: queue.unanswered.clone(),
            ..Self::default()
        };
        bridge.restore_stamps(&queue.stamps, &queue.pending);
        bridge
    }

    /// A bridge for a store that could not be reached with nothing earlier to go on. It holds the
    /// draft's queue verbatim so saving the draft cannot lose any of it.
    pub fn unknown(queue: DraftQueue) -> Self {
        Self {
            availability: Availability::Unknown,
            held: Some(queue),
            ..Self::default()
        }
    }

    /// Hold the old draft's entries until the migration can run. See `held_legacy`.
    pub fn hold_legacy(&mut self, queue: &DraftQueue) {
        self.held_legacy = DraftQueue {
            pending: queue.pending.clone(),
            last_known: None,
            stamps: queue.stamps.clone(),
            unanswered: HashMap::new(),
            asks: Vec::new(),
        };
    }

    /// The held entries as the screen now has them. A held key follows the screen: unchanged
    /// keeps the held value, changed holds the new decided value, and undone (the table dropped
    /// the key, or shows it Unresolved) drops it from the hold. The screen was drawn from the
    /// held entries, so a key missing from it was removed by the reviewer. Still never planned.
    fn held_now(&self, desired: &HashMap<String, Disposition>) -> HashMap<String, Disposition> {
        self.held_legacy
            .pending
            .iter()
            .filter_map(|(key, held)| match desired.get(key) {
                Some(d) if d.state.is_decided() => Some((key.clone(), d.clone())),
                Some(_) | None if !held.state.is_decided() => Some((key.clone(), held.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn availability(&self) -> Availability {
        self.availability
    }

    /// The inspection the screen is showing, as the store reported it at load.
    pub fn set_run_id(&mut self, run_id: &str) {
        self.run_id = run_id.to_string();
    }

    /// The stale decisions the store reported waiting on rows of the latest inspection.
    pub fn set_stale(&mut self, standings: &[SiteStanding]) {
        self.stale = standings
            .iter()
            .filter_map(|s| Some((s.key.clone(), s.stale.as_ref()?.decision_id.clone())))
            .collect();
    }

    /// The rows whose group decision does not count any more are open: nothing on them is stored as
    /// far as this queue is concerned. So the same decision made on such a row is sent, and nothing
    /// is sent or taken back on its own. The record is still the live one a new decision names.
    pub fn open_the_stopped(&mut self, standings: &[SiteStanding]) {
        for s in standings.iter().filter(|s| s.stopped.is_some()) {
            self.synced.remove(&s.key);
        }
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Stamp every change that is new or newly different since it was last seen with the run and
    /// the time it is decided at. Call it whenever the screen's map changes, before planning:
    /// a change flushed later still carries the moment and the run it was made on.
    pub fn observe(&mut self, desired: &HashMap<String, Disposition>, run_id: &str, now: &str) {
        let pending: HashMap<String, Disposition> = self
            .plan(desired, false)
            .into_iter()
            .map(|op| match op {
                BridgeOp::Post {
                    key, disposition, ..
                } => (key, disposition),
                BridgeOp::Revoke { key, .. } => (key, Disposition::default()),
            })
            // A held key the reviewer changed is a new decision: it is stamped now.
            .chain(
                self.held_now(desired)
                    .into_iter()
                    .filter(|(k, d)| self.held_legacy.pending.get(k) != Some(d)),
            )
            .chain(self.doubtful(desired))
            .collect();
        // A row with a change that waits shows that change, and not what the store has got since: the
        // next one was made over the same record.
        let mut seen_before: HashMap<String, String> = HashMap::new();
        self.stamps.retain(|k, (d, stamp)| {
            let stays = pending.get(k) == Some(d);
            if let Some(seen) = stamp.seen.take_if(|_| !stays) {
                seen_before.insert(k.clone(), seen);
            }
            stays
        });
        for (key, d) in pending {
            let last_live = || self.live.is_some().then(|| self.last_live(&key));
            let seen = seen_before.remove(&key).or_else(last_live);
            let replaces = self.stale.get(&key).cloned();
            self.stamps.entry(key).or_insert_with(|| {
                (
                    d,
                    Stamp {
                        run_id: run_id.to_string(),
                        at: now.to_string(),
                        seen,
                        replaces,
                        seen_severity: None,
                        leaves: None,
                    },
                )
            });
        }
    }

    /// Put back the stamps a draft carried, for the changes that are still pending.
    pub fn restore_stamps(
        &mut self,
        stamps: &HashMap<String, Stamp>,
        pending: &HashMap<String, Disposition>,
    ) {
        for (key, stamp) in stamps {
            if let Some(d) = pending.get(key) {
                self.stamps.insert(key.clone(), (d.clone(), stamp.clone()));
            }
        }
    }

    /// The requests that would make the store equal `desired`, in key order, leaving out a
    /// change the store has refused until the screen asks for something different.
    pub fn next_ops(&self, desired: &HashMap<String, Disposition>) -> Vec<BridgeOp> {
        self.plan(desired, true)
    }

    /// Whether the store holds `d` on the row as far as this screen knows.
    fn holds(&self, key: &str, d: &Disposition) -> bool {
        self.synced
            .get(key)
            .is_some_and(|s| stored_alike(&s.disposition, d))
    }

    fn plan(&self, desired: &HashMap<String, Disposition>, skip_refused: bool) -> Vec<BridgeOp> {
        let mut ops: Vec<BridgeOp> = Vec::new();
        for (key, d) in desired {
            let Some(state) = state_of(d) else {
                continue;
            };
            if self.held_legacy.pending.contains_key(key) {
                continue;
            }
            if self.holds(key, d) || self.given_up.get(key) == Some(d) {
                continue;
            }
            if skip_refused
                && self
                    .refused
                    .get(key)
                    .is_some_and(|r| r.wanted.as_ref() == Some(d))
            {
                continue;
            }
            let stamp = self
                .stamps
                .get(key)
                .filter(|(sd, _)| sd == d)
                .map(|(_, s)| s);
            ops.push(BridgeOp::Post {
                key: key.clone(),
                disposition: d.clone(),
                request: Box::new(NewDecisionReq {
                    seen_severity: stamp.and_then(|s| s.seen_severity.clone()),
                    seen_decision: stamp.and_then(|s| s.seen.clone()),
                    seen_members: None,
                    replaces: stamp.and_then(|s| s.replaces.clone()),
                    ruling_scope: None,
                    scope: Scope::Site,
                    key: key.clone(),
                    state,
                    reason: d.reason.trim().to_string(),
                    decided_by: String::new(),
                    needed_me: None,
                    sample_verdict: None,
                    except: Vec::new(),
                    run_id: stamp.map(|s| s.run_id.clone()).unwrap_or_default(),
                    decided_at: stamp.map(|s| s.at.clone()).unwrap_or_default(),
                }),
            });
        }
        for (key, synced) in &self.synced {
            if self.held_legacy.pending.contains_key(key) {
                continue;
            }
            if desired.get(key).is_some_and(|d| d.state.is_decided()) {
                continue;
            }
            if skip_refused && self.refused.get(key).is_some_and(|r| r.wanted.is_none()) {
                continue;
            }
            if self.given_up.contains_key(key) && !desired.contains_key(key) {
                continue;
            }
            let decision_ids = self.to_take_back(key, synced);
            if decision_ids.is_empty() && !synced.ids.is_empty() {
                continue;
            }
            ops.push(BridgeOp::Revoke {
                key: key.clone(),
                decision_ids: decision_ids.to_vec(),
            });
        }
        ops.sort_by(|a, b| op_key(a).cmp(op_key(b)));
        ops
    }

    /// The records on the row that an undo waiting there takes back: all of them, or the ones after
    /// the record it leaves.
    fn to_take_back<'a>(&self, key: &str, synced: &'a Synced) -> &'a [String] {
        let leaves = self.stamps.get(key).and_then(|(_, s)| s.leaves.as_ref());
        let left = leaves.and_then(|id| synced.ids.iter().position(|there| there == id));
        &synced.ids[left.map_or(0, |at| at + 1)..]
    }

    /// The record that stays on a row shown without a decision. When an undo waits there it is the
    /// one that undo leaves, so none after Move to Unresolved. Otherwise it is the record in force,
    /// unless that counts as the row's decision.
    pub(crate) fn left_under(&self, key: &str) -> Option<String> {
        match self.stamps.get(key) {
            Some((waits, stamp)) if !waits.state.is_decided() => stamp.leaves.clone(),
            _ if self.synced.contains_key(key) => None,
            _ => Some(self.last_live(key)).filter(|id| !id.is_empty()),
        }
    }

    /// The undo that waits on the row takes back what was decided after the record `id` only.
    pub(crate) fn note_leaves(&mut self, key: &str, id: String) {
        if let Some((_, stamp)) = self.stamps.get_mut(key) {
            stamp.leaves = Some(id);
        }
    }

    /// The record in force on the row as far as this screen knows, blank for none.
    pub(crate) fn last_live(&self, key: &str) -> String {
        self.live
            .as_ref()
            .and_then(|live| live.get(key)?.last().cloned())
            .unwrap_or_default()
    }

    /// The record in force on the row when this queue stored it itself; `None` when the row holds
    /// nothing, or a record made elsewhere.
    pub(crate) fn own_live(&self, key: &str) -> Option<String> {
        let own = self.own.get(key)?;
        (*own == self.last_live(key)).then(|| own.clone())
    }

    /// Take over from the bridge before a read which records are this queue's own. `found` are the
    /// ones the read turned out to be its work.
    pub(crate) fn carry_own(&mut self, before: &Self, found: &HashMap<String, String>) {
        self.own.clone_from(&before.own);
        let found = found.iter().filter(|(_, id)| !id.is_empty());
        self.own
            .extend(found.map(|(key, id)| (key.clone(), id.clone())));
    }

    /// Take over from the bridge before a read what the store refused. A read changes nothing about
    /// a refusal, so the change is not sent again for it; only when the row has another record in
    /// force by now is it a new question.
    pub(crate) fn carry_refused(&mut self, before: &Self) {
        for (key, refused) in before.refused.iter().filter(|(_, r)| !r.until_read) {
            if self.last_live(key) == before.last_live(key) {
                self.refused.insert(key.clone(), refused.clone());
            }
        }
    }

    /// The refusal of the row's change stands only until the store is read again.
    pub(crate) fn refused_until_read(&mut self, key: &str) {
        if let Some(refused) = self.refused.get_mut(key) {
            refused.until_read = true;
        }
    }

    /// The reviewer asks again for what the store refused on the row: it is a change made now and
    /// is sent once more. What was seen on the row is what it was: the row shows the change that
    /// waits, and not what the store has got since.
    pub(crate) fn ask_again(&mut self, key: &str, run_id: &str, now: &str) {
        if self.refused.remove(key).is_none() {
            return;
        }
        let replaces = self.stale.get(key).cloned();
        if let Some((_, stamp)) = self.stamps.get_mut(key) {
            *stamp = Stamp {
                run_id: run_id.to_string(),
                at: now.to_string(),
                seen: stamp.seen.take(),
                replaces,
                seen_severity: None,
                leaves: None,
            };
        }
    }

    /// `op` is on its way. Until it is answered, or the store was read again, nobody knows what
    /// the store holds of it.
    pub fn sending(&mut self, op: &BridgeOp) {
        let sent = self.as_sent(op);
        let requests = self.unanswered.entry(op_key(op).to_string()).or_default();
        match requests.iter_mut().find(|r| r.sent == sent) {
            Some(again) => again.looked_for = false,
            None => requests.push(Unanswered {
                sent,
                known: self.known.get(op_key(op)).cloned().unwrap_or_default(),
                looked_for: false,
            }),
        }
    }

    /// `req`, which another part of the screen sent, got no answer. It waits as the row's change
    /// from here on, with the moment and the inspection it was made on, and is in doubt.
    pub fn decision_unanswered(&mut self, req: &NewDecisionReq, disposition: &Disposition) {
        self.sending(&BridgeOp::Post {
            key: req.key.clone(),
            disposition: disposition.clone(),
            request: Box::new(req.clone()),
        });
        let last_live = self.live.is_some().then(|| self.last_live(&req.key));
        let stamp = Stamp {
            run_id: req.run_id.clone(),
            at: req.decided_at.clone(),
            seen: req.seen_decision.clone().or(last_live),
            replaces: req.replaces.clone(),
            seen_severity: req.seen_severity.clone(),
            leaves: None,
        };
        self.stamps
            .insert(req.key.clone(), (disposition.clone(), stamp));
        self.refused.remove(&req.key);
        self.given_up.remove(&req.key);
        self.lost_touch();
    }

    /// An undo of the record `decision_id`, which another part of the screen sent, got no answer.
    /// It is in doubt, on the row it answers. `None` unless that is the only record on its row.
    ///
    /// With `whole_row` it took back everything on the row, so it can have earlier ones under it.
    pub fn undo_unanswered(&mut self, decision_id: &str, whole_row: bool) -> Option<String> {
        let all_of_it = |ids: &[String]| match whole_row {
            true => ids.last().is_some_and(|last| last == decision_id),
            false => ids == [decision_id],
        };
        let (key, ids) = self
            .synced
            .iter()
            .find(|(_, s)| all_of_it(&s.ids))
            .map(|(key, s)| (key.clone(), s.ids.clone()))?;
        self.sending(&BridgeOp::Revoke {
            key: key.clone(),
            decision_ids: ids,
        });
        self.lost_touch();
        Some(key)
    }

    /// The store answered `op` and did not carry it out.
    pub fn not_stored(&mut self, op: &BridgeOp) {
        let (key, sent) = (op_key(op), self.as_sent(op));
        if let Some(requests) = self.unanswered.get_mut(key) {
            requests.retain(|r| r.sent != sent);
            if requests.is_empty() {
                self.unanswered.remove(key);
            }
        }
    }

    fn as_sent(&self, op: &BridgeOp) -> Sent {
        match op {
            BridgeOp::Post {
                disposition,
                request,
                ..
            } => Sent::Decision {
                disposition: disposition.clone(),
                at: request.decided_at.clone(),
            },
            BridgeOp::Revoke { key, .. } => Sent::Undo {
                over: self
                    .live
                    .as_ref()
                    .and_then(|live| live.get(key).cloned())
                    .unwrap_or_default(),
            },
        }
    }

    /// The requests as a read of the store left them.
    pub fn restore_unanswered(&mut self, unanswered: HashMap<String, Vec<Unanswered>>) {
        self.unanswered = unanswered;
    }

    /// Whether a request is out, or was never answered and not looked for in the store since.
    pub fn in_doubt(&self) -> bool {
        self.unanswered.values().flatten().any(|r| !r.looked_for)
    }

    /// The rows in doubt as the screen has them. They wait until a read of the store has settled
    /// them, also when the store seems to hold what the screen shows.
    fn doubtful<'a>(
        &'a self,
        desired: &'a HashMap<String, Disposition>,
    ) -> impl Iterator<Item = (String, Disposition)> + 'a {
        self.unanswered
            .iter()
            .filter(|(_, requests)| requests.iter().any(|r| !r.looked_for))
            .map(|(key, _)| {
                let shown = desired.get(key).filter(|d| d.state.is_decided());
                (key.clone(), shown.cloned().unwrap_or_default())
            })
    }

    /// Whether the decision that stands in the way of the one on `key` may be this queue's own: an
    /// earlier request that arrived after the store was last read.
    pub fn may_be_ours(&self, key: &str) -> bool {
        self.unanswered.contains_key(key)
            && self
                .stamps
                .get(key)
                .is_some_and(|(_, stamp)| stamp.seen == Some(self.last_live(key)))
    }

    /// The store accepted the post for `key`; `decision_id` is the new record.
    pub fn ack_post(&mut self, key: &str, disposition: Disposition, decision_id: String) {
        let entry = self.synced.entry(key.to_string()).or_insert(Synced {
            disposition: disposition.clone(),
            ids: Vec::new(),
        });
        entry.disposition = disposition;
        entry.ids.push(decision_id.clone());
        // An earlier request that arrives now is refused: it was made before this record.
        self.unanswered.remove(key);
        self.own.insert(key.to_string(), decision_id.clone());
        self.stale.remove(key);
        self.known
            .entry(key.to_string())
            .or_default()
            .push(decision_id.clone());
        if let Some(live) = self.live.as_mut() {
            live.entry(key.to_string()).or_default().push(decision_id);
        }
        self.live_changed(key);
    }

    /// This screen itself just changed what is live on the row. A decision made while that request
    /// was on its way was made over it.
    fn live_changed(&mut self, key: &str) {
        let (stored, seen) = (
            self.synced.get(key).map(|s| &s.disposition),
            self.last_live(key),
        );
        match self.stamps.get_mut(key) {
            Some((d, stamp)) if stored != Some(d) => {
                stamp.seen = Some(seen);
                stamp.replaces = self.stale.get(key).cloned();
            }
            _ => {
                self.stamps.remove(key);
            }
        }
        self.refused.remove(key);
    }

    /// The store refused `wanted` because the row was decided again elsewhere: the newer decision
    /// stands and this change is dropped. Read the store to see it.
    pub fn give_up(&mut self, key: &str, wanted: &Disposition) {
        self.stamps.remove(key);
        self.refused.remove(key);
        self.unanswered.remove(key);
        self.given_up.insert(key.to_string(), wanted.clone());
    }

    /// The store that was read before cannot be reached now: what is known of it stands.
    /// One that was never read stays unknown.
    pub fn lost_touch(&mut self) {
        if self.availability != Availability::Unknown {
            self.availability = Availability::LastKnown;
        }
    }

    /// What the change that waits on the row says about what its reviewer saw there: the stale
    /// decision and how severe the row was. The table that made `req` showed both.
    pub(crate) fn note_shown(&mut self, req: &NewDecisionReq) {
        if let Some((_, stamp)) = self.stamps.get_mut(&req.key) {
            stamp.replaces = req.replaces.clone();
            stamp.seen_severity = req.seen_severity.clone();
        }
    }

    /// How severe the row was shown when the change that waits on it was made.
    pub(crate) fn shown_severity(&self, key: &str) -> Option<String> {
        self.stamps.get(key)?.1.seen_severity.clone()
    }

    /// The change that waits on the row is an earlier one again, made when the row was shown with
    /// this severity.
    pub(crate) fn note_severity(&mut self, key: &str, severity: Option<String>) {
        if let Some((_, stamp)) = self.stamps.get_mut(key) {
            stamp.seen_severity = severity;
        }
    }

    /// Whether the decision on the row is not the one the reviewer took back: it was decided again
    /// elsewhere while the undo waited.
    pub fn undo_is_late(&self, key: &str) -> bool {
        let seen = self.stamps.get(key).and_then(|(_, s)| s.seen.as_deref());
        let live = self.last_live(key);
        seen.is_some_and(|seen| !live.is_empty() && live != seen)
    }

    /// Whether `op`, planned a moment ago, is still what the screen asks for and the store lacks.
    pub fn still_planned(&self, op: &BridgeOp, desired: &HashMap<String, Disposition>) -> bool {
        match op {
            BridgeOp::Post {
                key, disposition, ..
            } => {
                desired.get(key) == Some(disposition)
                    && !self.holds(key, disposition)
                    && self.given_up.get(key) != Some(disposition)
            }
            BridgeOp::Revoke { key, decision_ids } => {
                !desired.get(key).is_some_and(|d| d.state.is_decided())
                    && (self.synced.get(key))
                        .is_some_and(|s| self.to_take_back(key, s) == decision_ids.as_slice())
            }
        }
    }

    /// The store revoked the records `revoked` of the site (or had already).
    pub fn ack_revoke(&mut self, key: &str, revoked: &[String]) {
        self.synced.remove(key);
        if let Some(records) = self.live.as_mut().and_then(|live| live.get_mut(key)) {
            records.retain(|id| !revoked.contains(id));
        }
        if let Some(requests) = self.unanswered.get_mut(key) {
            requests.retain(|r| matches!(r.sent, Sent::Decision { .. }));
            if requests.is_empty() {
                self.unanswered.remove(key);
            }
        }
        self.live_changed(key);
    }

    /// The store refused the change `op` planned. It stays pending and is remembered, so one
    /// refusal never blocks another key and is not sent again until the screen changes it.
    pub fn nack(&mut self, op: &BridgeOp, site: &str, reason: &str) {
        let (key, wanted) = match op {
            BridgeOp::Post {
                key, disposition, ..
            } => (key, Some(disposition.clone())),
            BridgeOp::Revoke { key, .. } => (key, None),
        };
        self.refused.insert(
            key.clone(),
            RefusedAt {
                wanted,
                site: site.to_string(),
                reason: reason.to_string(),
                until_read: false,
            },
        );
    }

    /// The refusals that still stand: for a change the screen still asks for.
    pub fn refusals(&self, desired: &HashMap<String, Disposition>) -> Vec<Refusal> {
        let mut out: Vec<Refusal> = self
            .refused
            .iter()
            .filter(|(key, r)| match &r.wanted {
                Some(d) => desired.get(*key) == Some(d),
                None => !desired.get(*key).is_some_and(|d| d.state.is_decided()),
            })
            .map(|(key, r)| Refusal {
                key: key.clone(),
                site: r.site.clone(),
                reason: r.reason.clone(),
                undo: r.wanted.is_none(),
            })
            .collect();
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }

    /// What the draft must keep: every change the store does not yet hold, refused ones
    /// included, and every row in doubt. A decided entry is a change to post; an Unresolved entry
    /// is an undo to revoke.
    pub fn pending(&self, desired: &HashMap<String, Disposition>) -> HashMap<String, Disposition> {
        let held = self.held_now(desired);
        self.plan(desired, false)
            .into_iter()
            .map(|op| match op {
                BridgeOp::Post {
                    key, disposition, ..
                } => (key, disposition),
                BridgeOp::Revoke { key, .. } => (key, Disposition::default()),
            })
            .chain(held)
            .chain(self.doubtful(desired))
            .collect()
    }

    /// The stored decisions as this bridge last knew them.
    pub fn snapshot(&self) -> HashMap<String, Disposition> {
        self.synced
            .iter()
            .map(|(k, s)| (k.clone(), s.disposition.clone()))
            .collect()
    }

    /// Everything the draft keeps of the queue. While the state is Unknown that is the queue as
    /// it was loaded, untouched.
    pub fn draft_queue(&self, desired: &HashMap<String, Disposition>) -> DraftQueue {
        if self.availability == Availability::Unknown {
            return self.held.clone().unwrap_or_default();
        }
        let pending = self.pending(desired);
        let stamps = self
            .stamps
            .iter()
            .filter(|(k, (d, _))| pending.get(*k) == Some(d))
            .map(|(k, (_, s))| (k.clone(), s.clone()))
            .chain(
                self.held_legacy
                    .stamps
                    .iter()
                    .filter(|(k, _)| {
                        pending.get(*k) == self.held_legacy.pending.get(*k)
                            && !self.stamps.contains_key(*k)
                    })
                    .map(|(k, s)| (k.clone(), s.clone())),
            )
            .collect();
        DraftQueue {
            pending,
            last_known: Some(self.snapshot()),
            stamps,
            unanswered: self.unanswered.clone(),
            asks: Vec::new(),
        }
    }

    /// The changes the store does not hold, as the export request lists them. The release gate
    /// refuses an export while there are any.
    pub fn unsynced(&self, desired: &HashMap<String, Disposition>) -> Vec<UnsyncedChange> {
        let waits: BTreeMap<String, Disposition> = self.pending(desired).into_iter().collect();
        let stamps = self.draft_queue(desired).stamps;
        let decided_at = |key: &str| stamps.get(key).map(|s| s.at.clone()).unwrap_or_default();
        waits
            .into_iter()
            .map(|(key, d)| match d.state.is_decided() {
                true => UnsyncedChange {
                    decided_at: decided_at(&key),
                    key,
                    change: UnsyncedKind::Decision,
                },
                false => UnsyncedChange {
                    key,
                    change: UnsyncedKind::Undo,
                    decided_at: String::new(),
                },
            })
            .collect()
    }
}

fn ids_of(records: &[&Decision]) -> Vec<String> {
    records.iter().map(|d| d.id.clone()).collect()
}

fn op_key(op: &BridgeOp) -> &str {
    match op {
        BridgeOp::Post { key, .. } | BridgeOp::Revoke { key, .. } => key,
    }
}

/// What the reviewer changed on the screen between `before` and `now`, in the shape of a queue's
/// pending changes: a new or different decision as it stands, and an Unresolved entry for one that
/// was taken back. A load that was out meanwhile puts these over what it read
/// ([`overlay_pending`]), so its answer never undoes a decision made while it was being read.
pub fn changes_since(
    before: &HashMap<String, Disposition>,
    now: &HashMap<String, Disposition>,
) -> HashMap<String, Disposition> {
    let made = now
        .iter()
        .filter(|(key, d)| before.get(*key) != Some(*d))
        .map(|(key, d)| (key.clone(), d.clone()));
    let taken_back = before
        .keys()
        .filter(|key| !now.contains_key(*key))
        .map(|key| (key.clone(), Disposition::default()));
    made.chain(taken_back).collect()
}

/// The map the review screen shows after a load: what the store holds with the draft's pending
/// changes over it (an Unresolved entry removes the site).
pub fn overlay_pending(
    mut stored: HashMap<String, Disposition>,
    pending: &HashMap<String, Disposition>,
) -> HashMap<String, Disposition> {
    for (key, d) in pending {
        if d.state.is_decided() {
            stored.insert(key.clone(), d.clone());
        } else {
            stored.remove(key);
        }
    }
    stored
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_api_types::decisions::Scope;

    fn decision(id: &str, key: &str, state: DecisionState, reason: &str) -> Decision {
        Decision {
            ruling_scope: None,
            id: id.into(),
            key: key.into(),
            state,
            reason: reason.into(),
            scope: Scope::Site,
            applies_to: Vec::new(),
            except: Vec::new(),
            inherited_from: None,
            decided_by: "zach".into(),
            decided_at: "2026-11-04T09:00:00Z".into(),
            run_id: "insp-1".into(),
            engine_version: "v".into(),
            needed_me: None,
            sample_verdict: None,
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        }
    }

    /// A load that was out while the reviewer decided one row, changed another and took a third
    /// back: all three stand over what it read, and a row nobody touched reads as stored.
    #[test]
    fn what_changed_during_a_load_goes_over_its_answer() {
        let decided = |state: TriageState| Disposition {
            state,
            ..Disposition::default()
        };
        let before = HashMap::from([
            ("changed".to_string(), decided(TriageState::Confirmed)),
            ("taken back".to_string(), decided(TriageState::Confirmed)),
            ("same".to_string(), decided(TriageState::Confirmed)),
        ]);
        let now = HashMap::from([
            ("new".to_string(), decided(TriageState::Confirmed)),
            ("changed".to_string(), decided(TriageState::TechDebt)),
            ("same".to_string(), decided(TriageState::Confirmed)),
        ]);
        let made = changes_since(&before, &now);
        assert!(!made.contains_key("same"), "nothing changed there");

        let read = HashMap::from([
            ("changed".to_string(), decided(TriageState::Confirmed)),
            ("taken back".to_string(), decided(TriageState::Confirmed)),
            ("same".to_string(), decided(TriageState::Ignored)),
        ]);
        let shown = overlay_pending(read, &made);
        assert_eq!(shown["new"].state, TriageState::Confirmed);
        assert_eq!(shown["changed"].state, TriageState::TechDebt);
        assert!(!shown.contains_key("taken back"));
        assert_eq!(shown["same"].state, TriageState::Ignored, "as stored");
    }

    #[test]
    fn stored_decisions_become_the_triage_tables_map() {
        let mut revoked = decision("d3", "k3", DecisionState::Ignored, "gone");
        revoked.revoked_at = Some("2026-11-05T09:00:00Z".into());
        let map = dispositions_from_decisions(&[
            decision("d1", "k1", DecisionState::TechDebtNow, "fix now"),
            decision("d2", "k2", DecisionState::Confirmed, ""),
            revoked,
            decision(
                "d4",
                "k4",
                DecisionState::MergedInto("k1".into()),
                "same cause",
            ),
            // The later ruling on a site is the one shown.
            decision("d5", "k2", DecisionState::FalsePositive, "generated"),
        ]);
        assert_eq!(
            map.len(),
            2,
            "revoked and merged records have no table entry"
        );
        assert_eq!(map["k1"].state, TriageState::TechDebt);
        assert_eq!(map["k1"].bucket, TechDebtBucket::Now);
        assert_eq!(map["k2"].state, TriageState::FalsePositive);
        assert_eq!(map["k2"].reason, "generated");
    }

    #[test]
    fn an_old_drafts_dispositions_become_the_migration_request() {
        let mut draft = HashMap::new();
        draft.insert(
            "old1".to_string(),
            Disposition {
                state: TriageState::TechDebt,
                reason: "later".into(),
                bucket: TechDebtBucket::Now,
            },
        );
        draft.insert("old2".to_string(), Disposition::default());
        let req = migration_request(&draft).expect("one decided entry");
        assert!(req.migrated_from_draft);
        assert_eq!(
            req.dispositions.len(),
            1,
            "an Unresolved entry is not carried"
        );
        let d = &req.dispositions["old1"];
        assert_eq!(
            (d.state.as_str(), d.reason.as_str(), d.bucket.as_str()),
            ("TechDebt", "later", "Now")
        );
        assert!(migration_request(&HashMap::new()).is_none());
        let mut only_unresolved = HashMap::new();
        only_unresolved.insert("k".to_string(), Disposition::default());
        assert!(migration_request(&only_unresolved).is_none());
    }

    #[test]
    fn the_migration_outcome_carries_the_session_on() {
        let mut dispositions = BTreeMap::new();
        dispositions.insert(
            "site-key".to_string(),
            DraftDisposition {
                state: "Ignored".into(),
                reason: "fixture".into(),
                bucket: "Later".into(),
                decided_at: String::new(),
            },
        );
        dispositions.insert(
            "mystery".to_string(),
            DraftDisposition {
                state: "FromTheFuture".into(),
                reason: String::new(),
                bucket: String::new(),
                decided_at: String::new(),
            },
        );
        let map = dispositions_from_migration(&MigrationOutcome {
            already_migrated: false,
            migrated: 2,
            unmatched: Vec::new(),
            skipped: 0,
            dispositions,
        });
        assert_eq!(map.len(), 1);
        assert_eq!(map["site-key"].state, TriageState::Ignored);
        assert_eq!(map["site-key"].reason, "fixture");
    }

    /// A merge needs its target, which only the merge route takes: the table's write-through
    /// never posts one, and never revokes one the table shows as merged.
    #[test]
    fn the_write_through_never_posts_or_revokes_a_merge() {
        let merged = Disposition {
            state: TriageState::MergedInto,
            reason: "same cause".to_string(),
            bucket: TechDebtBucket::Later,
        };
        assert_eq!(state_of(&merged), None);
        let mut desired = HashMap::new();
        desired.insert("k1".to_string(), merged);
        let bridge = DecisionBridge::from_decisions(&[]);
        assert!(
            bridge.next_ops(&desired).is_empty(),
            "nothing to post for a merge"
        );
    }

    fn disp(state: TriageState, reason: &str) -> Disposition {
        Disposition {
            state,
            reason: reason.into(),
            bucket: TechDebtBucket::Later,
        }
    }

    fn map(entries: &[(&str, Disposition)]) -> HashMap<String, Disposition> {
        entries
            .iter()
            .map(|(k, d)| ((*k).to_string(), d.clone()))
            .collect()
    }

    #[test]
    fn a_new_or_changed_disposition_is_a_post_and_an_unchanged_one_is_not() {
        let stored = [decision("d1", "k1", DecisionState::Ignored, "fixture")];
        let bridge = DecisionBridge::from_decisions(&stored);
        let same = map(&[("k1", disp(TriageState::Ignored, "fixture"))]);
        assert!(
            bridge.next_ops(&same).is_empty(),
            "the store already holds it"
        );

        let desired = map(&[
            // A reason edit is a change.
            ("k1", disp(TriageState::Ignored, "fixture, generated")),
            ("k2", disp(TriageState::Confirmed, "")),
            (
                "k3",
                Disposition {
                    state: TriageState::TechDebt,
                    reason: String::new(),
                    bucket: TechDebtBucket::Now,
                },
            ),
            // Unresolved with nothing stored is nothing.
            ("k4", Disposition::default()),
        ]);
        let ops = bridge.next_ops(&desired);
        let keys: Vec<&str> = ops
            .iter()
            .map(|o| match o {
                BridgeOp::Post { key, .. } | BridgeOp::Revoke { key, .. } => key.as_str(),
            })
            .collect();
        assert_eq!(keys, vec!["k1", "k2", "k3"]);
        let BridgeOp::Post { request, .. } = &ops[2] else {
            panic!("a post")
        };
        assert_eq!(request.scope, Scope::Site);
        assert_eq!(request.state, DecisionState::TechDebtNow);
        assert_eq!(request.key, "k3");
        let BridgeOp::Post { request, .. } = &ops[0] else {
            panic!("a post")
        };
        assert_eq!(request.reason, "fixture, generated");
    }

    #[test]
    fn going_back_to_unresolved_revokes_every_live_record_of_the_site() {
        let mut inherited = decision("n1.00000", "k1", DecisionState::Confirmed, "group");
        inherited.inherited_from = Some("n1".into());
        let mut node = decision("n1", "rule:X", DecisionState::Confirmed, "group");
        node.scope = Scope::Node("rule:X".into());
        node.applies_to = vec!["k1".into()];
        let later = decision("d2", "k1", DecisionState::Ignored, "own ruling");
        let bridge = DecisionBridge::from_decisions(&[node, inherited, later]);

        for desired in [HashMap::new(), map(&[("k1", Disposition::default())])] {
            assert_eq!(
                bridge.next_ops(&desired),
                vec![BridgeOp::Revoke {
                    key: "k1".into(),
                    decision_ids: vec!["n1.00000".into(), "d2".into()],
                }]
            );
        }
    }

    #[test]
    fn a_site_the_table_cannot_show_is_left_alone() {
        let merged = decision("d1", "k1", DecisionState::MergedInto("k2".into()), "same");
        let bridge = DecisionBridge::from_decisions(&[merged]);
        assert!(bridge.next_ops(&HashMap::new()).is_empty());
    }

    #[test]
    fn a_change_that_was_not_stored_stays_pending_and_comes_back_on_the_next_load() {
        let stored = [
            decision("d1", "k1", DecisionState::Ignored, "fixture"),
            decision("d2", "k2", DecisionState::Confirmed, ""),
        ];
        let mut bridge = DecisionBridge::from_decisions(&stored);
        // The screen: k1 undone, k2 untouched, k3 newly ignored.
        let desired = map(&[
            ("k2", disp(TriageState::Confirmed, "")),
            ("k3", disp(TriageState::Ignored, "dead code")),
        ]);
        let pending = bridge.pending(&desired);
        assert_eq!(pending.len(), 2, "only what the store lacks: {pending:?}");
        assert_eq!(pending["k3"].reason, "dead code");
        assert_eq!(pending["k1"].state, TriageState::Unresolved, "a revert");

        // The k3 post succeeds, the k1 revoke fails: only the revert is still pending.
        bridge.ack_post("k3", pending["k3"].clone(), "d3".into());
        let pending = bridge.pending(&desired);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending["k1"].state, TriageState::Unresolved);

        // Restart: the store still has k1; the draft's pending revert goes back over it.
        let shown = overlay_pending(dispositions_from_decisions(&stored), &pending);
        assert!(!shown.contains_key("k1"));
        assert!(shown.contains_key("k2"));
        // And the same plan is made again.
        let again = DecisionBridge::from_decisions(&stored);
        assert!(matches!(
            again.next_ops(&shown).as_slice(),
            [BridgeOp::Revoke { key, .. }] if key == "k1"
        ));
    }
}
