//! Loading the decision store into the review screen, and writing the screen's changes through
//! to it (review-tree design 3.5 and 3.6; the write-through bridge in [`crate::decisions`]).
//!
//! The logic lives here, behind [`DecisionTransport`], so the load and the sync loop are tested
//! with a fake store; the UI supplies the HTTP transport and nothing else.
//!
//! # Rules
//!
//! - A load that cannot read the store never draws a decision as Unresolved. With an earlier
//!   state to show it is [`Availability::LastKnown`]; without one it is [`Availability::Unknown`].
//!   Both carry a banner. Changes made meanwhile, undos included, are queued in the draft.
//! - The old draft's dispositions are migrated only when the server accepts them; a refusal
//!   (no scan rows yet, or the server down) leaves the draft as it was.
//! - The sync loop is per key. A change the store refuses is remembered and shown, and the next
//!   key goes on. Only an unreachable store ends the pass.
//! - A row decided elsewhere after this screen read it keeps that decision (#1713). The store
//!   refuses the change, the sync reads the store again, and the screen takes what is there. A
//!   change queued while the store could not be read is held to the same rule when it is read.

use std::cell::RefCell;
use std::collections::HashMap;

use camerata_api_types::decisions::{DecisionsResp, MigrateDraftReq, NewDecisionReq};

use crate::decisions::{
    decided_elsewhere, dispositions_from_decisions, migration_request, overlay_pending,
    Availability, BridgeOp, DecisionBridge, DraftQueue, Refusal, TakenRow,
};
use crate::triage::Disposition;

/// Shown while the stored decisions are the last ones read, not verified.
pub const LAST_KNOWN_BANNER: &str =
    "Decisions not loaded: the decision store could not be reached. \
You are seeing your decisions as of the last time it could be, plus what you have changed since. \
Changes are saved here and stored when it is reachable. An export waits until they are.";

/// Shown when there is nothing earlier to show.
pub const UNKNOWN_BANNER: &str = "Decisions not loaded: the decision store could not be reached, \
so what you have decided on these findings is unknown. It is not shown as Unresolved. Retry once \
the server is reachable.";

/// Why a request to the store did not succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpError {
    /// The store could not be asked (no connection, a server error). Nothing was decided about
    /// the change; it stays queued.
    Unreachable(String),
    /// The store answered and said no. `message` is its reason.
    Refused { status: u16, message: String },
    /// Only a draft migration meets this: the project has no scan rows yet, so the server holds
    /// the old decisions back (`409 no_rows`). The store is reachable and correct; it is not an
    /// outage, and the draft's queue stays as it is until rows exist.
    NoRows(String),
    /// The row was decided elsewhere after the screen read it (`409 decided_since`, #1713). The
    /// store kept that decision; `message` is its reason.
    DecidedSince(String),
}

/// The store, as the UI reaches it.
#[allow(async_fn_in_trait)]
pub trait DecisionTransport {
    /// `GET .../decisions`; `None` when it could not be read.
    async fn fetch(&self) -> Option<DecisionsResp>;
    /// `POST .../decisions` with the old draft's dispositions.
    async fn migrate(&self, req: &MigrateDraftReq) -> Result<(), OpError>;
    /// `POST .../decisions` with one site decision; returns what the store recorded.
    async fn post(&self, req: &NewDecisionReq) -> Result<Stored, OpError>;
    /// `POST .../decisions/:id/revoke`.
    async fn revoke(&self, decision_id: &str) -> Result<(), OpError>;
}

/// What the store answered for one site decision it recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// The new record's id.
    pub id: String,
    /// The record replaces a stale decision that was waiting on the row (#798): the store links
    /// it whether or not the request named one. The screen says so beside the decision (#1007).
    pub replaced: bool,
}

/// What a load made of the store.
pub struct Loaded {
    /// What the screen shows. Meaningful only when `bridge.availability()` is not Unknown.
    pub shown: HashMap<String, Disposition>,
    pub bridge: DecisionBridge,
    /// The banner to draw, when the state is not Live.
    pub banner: Option<&'static str>,
    /// The queued changes left out because their row was decided elsewhere while the store could
    /// not be read here (#1713): each row shows the decision the store holds.
    pub kept: Vec<String>,
}

impl Loaded {
    /// How the decision on `key` reads on this screen: never Unresolved when it is unknown.
    pub fn state_of(&self, key: &str) -> StateView {
        match self.bridge.availability() {
            Availability::Unknown => StateView::Unknown,
            _ => match self.shown.get(key) {
                Some(d) if d.state.is_decided() => StateView::Decided(d.clone()),
                _ => StateView::Unresolved,
            },
        }
    }
}

/// The decision state of a site as the screen may draw it.
#[derive(Debug, Clone, PartialEq)]
pub enum StateView {
    Decided(Disposition),
    Unresolved,
    /// The store could not be read and there is nothing earlier: not Unresolved.
    Unknown,
}

/// Read the store (migrating an old draft's dispositions first when the server has not), and
/// build what the screen shows from it and the draft's queue.
pub async fn load_decisions<T: DecisionTransport>(t: &T, queue: &DraftQueue) -> Loaded {
    let Some(mut got) = t.fetch().await else {
        return unreachable_store(queue);
    };
    let mut migrated_now = false;
    let mut held_back = false;
    if !got.migrated_from_draft {
        let req = migration_request(&queue.pending).unwrap_or(MigrateDraftReq {
            migrated_from_draft: true,
            dispositions: Default::default(),
        });
        // A refusal for want of scan rows is the server working as designed: the store is Live
        // with what it returned and the draft's queue waits, to be migrated on a later load.
        // Any other refusal or failure leaves the draft as it was and shows the banner.
        match t.migrate(&req).await {
            Ok(()) => match t.fetch().await {
                Some(again) => {
                    got = again;
                    migrated_now = true;
                }
                None => return unreachable_store(queue),
            },
            Err(OpError::NoRows(_)) => held_back = true,
            Err(_) => return unreachable_store(queue),
        }
    }
    let stored = dispositions_from_decisions(&got.decisions);
    // Right after a migration the draft's entries were the old ones, now in the store; otherwise
    // they are changes waiting to be stored.
    let mut pending = if migrated_now {
        HashMap::new()
    } else {
        queue.pending.clone()
    };
    // Entries held back are under their old keys, so they are compared with nothing.
    let kept = match &queue.last_known {
        Some(last_known) if !held_back => decided_elsewhere(last_known, &pending, &stored),
        _ => Vec::new(),
    };
    for key in &kept {
        pending.remove(key);
    }
    let mut bridge = DecisionBridge::from_decisions(&got.decisions);
    bridge.restore_stamps(&queue.stamps, &pending);
    if held_back {
        // Under their old keys these entries would be posted as site decisions that match no
        // row; they wait, untouched, for the migration.
        bridge.hold_legacy(queue);
    }
    bridge.set_run_id(&got.latest_run_id);
    Loaded {
        shown: overlay_pending(stored, &pending),
        bridge,
        banner: None,
        kept,
    }
}

fn unreachable_store(queue: &DraftQueue) -> Loaded {
    match &queue.last_known {
        Some(last_known) => Loaded {
            shown: overlay_pending(last_known.clone(), &queue.pending),
            bridge: DecisionBridge::from_last_known(last_known, queue),
            banner: Some(LAST_KNOWN_BANNER),
            kept: Vec::new(),
        },
        None => Loaded {
            shown: queue
                .pending
                .iter()
                .filter(|(_, d)| d.state.is_decided())
                .map(|(k, d)| (k.clone(), d.clone()))
                .collect(),
            bridge: DecisionBridge::unknown(queue.clone()),
            banner: Some(UNKNOWN_BANNER),
            kept: Vec::new(),
        },
    }
}

/// What one run of the sync loop did.
#[derive(Debug, Default, PartialEq)]
pub struct SyncOutcome {
    /// At least one change was stored (or revoked): the draft's queue shrank.
    pub stored_any: bool,
    /// The store could not be reached; the pass ended there and the rest stays queued.
    pub unreachable: Option<String>,
    /// Changes the store has refused that the screen still asks for, one per key.
    pub refused: Vec<Refusal>,
    /// Every site decision the store recorded in this run, by key, in order, with whether it
    /// replaced a stale decision (#1007). A key decided twice is here twice.
    pub posted: Vec<(String, bool)>,
    /// The rows that took the store's decision when it was read again (#1713), `kept` on each
    /// that kept a decision made elsewhere over the change this screen asked for.
    pub taken: Vec<TakenRow>,
}

impl SyncOutcome {
    /// How many rows kept a decision made elsewhere.
    pub fn kept_count(&self) -> usize {
        self.taken.iter().filter(|r| r.kept).count()
    }
}

/// How often one sync reads the store again: a store that keeps changing under it is left to the
/// next sync, and the refusal stands on the screen until then.
const MAX_READS: usize = 3;

/// Make the requests the bridge plans until the store equals the screen, re-reading the screen
/// after every pass. `take` puts the rows that took the store's decision on the screen (#1713); it
/// is called before the screen is read again. `site_of` names a key in words for an error. The
/// borrow of `bridge` is never held across a request.
pub async fn sync_decisions<T, D, K, S>(
    bridge: &RefCell<DecisionBridge>,
    t: &T,
    desired: D,
    take: K,
    site_of: S,
) -> SyncOutcome
where
    T: DecisionTransport,
    D: Fn() -> HashMap<String, Disposition>,
    K: Fn(&[TakenRow]),
    S: Fn(&str) -> String,
{
    let mut out = SyncOutcome::default();
    if !bridge.borrow_mut().begin() {
        return out;
    }
    let mut reads = 0;
    'passes: loop {
        let want = desired();
        let ops = bridge.borrow().next_ops(&want);
        if ops.is_empty() {
            if reads == MAX_READS || !bridge.borrow().needs_reading(&want) {
                break;
            }
            reads += 1;
            // Not read: the refusals stand on the screen, and the next sync reads again.
            let Some(got) = t.fetch().await else {
                break;
            };
            let taken = bridge.borrow_mut().read_again(&got.decisions, &desired());
            take(&taken);
            out.taken.extend(taken);
            continue;
        }
        for op in ops {
            let result = match &op {
                BridgeOp::Post { request, .. } => t.post(request.as_ref()).await.map(Some),
                BridgeOp::Revoke { decision_ids, .. } => {
                    let mut last = Ok(None);
                    for id in decision_ids {
                        match t.revoke(id).await {
                            Ok(()) => {}
                            // Already gone, or already revoked: as good as revoked.
                            Err(OpError::Refused {
                                status: 404 | 409, ..
                            }) => {}
                            Err(e) => {
                                last = Err(e);
                                break;
                            }
                        }
                    }
                    last
                }
            };
            match (result, &op) {
                (
                    Ok(Some(stored)),
                    BridgeOp::Post {
                        key, disposition, ..
                    },
                ) => {
                    bridge
                        .borrow_mut()
                        .ack_post(key, disposition.clone(), stored.id);
                    out.posted.push((key.clone(), stored.replaced));
                    out.stored_any = true;
                }
                (Ok(_), BridgeOp::Revoke { key, .. }) => {
                    bridge.borrow_mut().ack_revoke(key);
                    out.stored_any = true;
                }
                (Ok(None), BridgeOp::Post { .. }) => {}
                (Err(OpError::Refused { message, .. } | OpError::NoRows(message)), op) => {
                    bridge.borrow_mut().nack(op, &site_of(op.key()), &message);
                }
                (Err(OpError::DecidedSince(message)), op) => {
                    let site = site_of(op.key());
                    bridge.borrow_mut().nack_decided_since(op, &site, &message);
                }
                (Err(OpError::Unreachable(e)), _) => {
                    out.unreachable = Some(e);
                    break 'passes;
                }
            }
        }
    }
    let mut b = bridge.borrow_mut();
    b.finish();
    out.refused = b.refusals(&desired());
    out
}

/// Read the store's decisions onto the screen again, sending nothing (#1716): the Queue follows the
/// decisions made in Review while it was away. A change of the screen's own that waits to be stored
/// stays as it is. `false` when nothing was read: a sync is running, or the store did not answer.
pub async fn follow_store<T, D, K>(
    bridge: &RefCell<DecisionBridge>,
    t: &T,
    desired: D,
    take: K,
) -> bool
where
    T: DecisionTransport,
    D: Fn() -> HashMap<String, Disposition>,
    K: Fn(&[TakenRow]),
{
    if !bridge.borrow_mut().begin() {
        return false;
    }
    let got = t.fetch().await;
    if let Some(got) = &got {
        let taken = bridge.borrow_mut().read_again(&got.decisions, &desired());
        take(&taken);
    }
    bridge.borrow_mut().finish();
    got.is_some()
}

#[cfg(test)]
mod tests;
