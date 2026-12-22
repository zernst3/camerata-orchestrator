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
//! - One queue for each project ([`crate::decision_queue`]) holds what is not stored yet.
//! - The sync loop is per key. A change the store refuses is remembered and shown, and the next
//!   key goes on. Only an unreachable store ends the pass.

use std::cell::RefCell;
use std::collections::HashMap;

use camerata_api_types::decisions::{DecisionsResp, MigrateDraftReq, NewDecisionReq};

use crate::decisions::{
    dispositions_from_decisions, migration_request, overlay_pending, Availability, BridgeOp,
    DecisionBridge, DraftQueue, Refusal,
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
    /// The row was decided again since this screen read it (`409 decision_changed`). The newer
    /// decision stands.
    Changed,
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
    let pending = if migrated_now {
        HashMap::new()
    } else {
        queue.pending.clone()
    };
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
    }
}

fn unreachable_store(queue: &DraftQueue) -> Loaded {
    match &queue.last_known {
        Some(last_known) => Loaded {
            shown: overlay_pending(last_known.clone(), &queue.pending),
            bridge: DecisionBridge::from_last_known(last_known, queue),
            banner: Some(LAST_KNOWN_BANNER),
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
    /// Decisions that were dropped because the row was decided again elsewhere, by key.
    pub changed: Vec<String>,
    /// Every site decision the store recorded in this run, by key, in order, with whether it
    /// replaced a stale decision (#1007). A key decided twice is here twice.
    pub posted: Vec<(String, bool)>,
}

/// Make the requests the bridge plans until the store equals the screen, re-reading the screen
/// after every pass. `site_of` names a key in words for an error. The borrow of `bridge` is never
/// held across a request.
///
/// Each request is made in its `turn`, and only if it is still what the screen asks for and the
/// store lacks by then. So two runs, or a run and a read of the store, never overlap, and a change
/// is sent once however many runs are out.
pub async fn sync_decisions<T, D, S>(
    bridge: &RefCell<DecisionBridge>,
    turn: &tokio::sync::Mutex<()>,
    t: &T,
    desired: D,
    site_of: S,
) -> SyncOutcome
where
    T: DecisionTransport,
    D: Desired,
    S: Fn(&str) -> String,
{
    let mut out = SyncOutcome::default();
    'passes: loop {
        if bridge.borrow().availability() != Availability::Live {
            break;
        }
        let ops = desired.with(|want| bridge.borrow().next_ops(want));
        if ops.is_empty() {
            break;
        }
        for op in ops {
            let _turn = turn.lock().await;
            if bridge.borrow().availability() != Availability::Live {
                break 'passes;
            }
            if !desired.with(|want| bridge.borrow().still_planned(&op, want)) {
                continue;
            }
            match &op {
                BridgeOp::Post {
                    key,
                    request,
                    disposition,
                } => match t.post(request.as_ref()).await {
                    Ok(stored) => {
                        bridge
                            .borrow_mut()
                            .ack_post(key, disposition.clone(), stored.id);
                        out.posted.push((key.clone(), stored.replaced));
                        out.stored_any = true;
                    }
                    Err(OpError::Changed) => {
                        bridge.borrow_mut().give_up(key, disposition);
                        out.changed.push(key.clone());
                    }
                    Err(OpError::Refused { message, .. } | OpError::NoRows(message)) => {
                        bridge.borrow_mut().nack(&op, &site_of(key), &message);
                    }
                    Err(OpError::Unreachable(e)) => {
                        out.unreachable = Some(e);
                        break 'passes;
                    }
                },
                BridgeOp::Revoke { key, .. } if bridge.borrow().undo_is_late(key) => {
                    bridge.borrow_mut().give_up(key, &Disposition::default());
                    out.changed.push(key.clone());
                }
                BridgeOp::Revoke { key, decision_ids } => {
                    let mut last = Ok(());
                    for id in decision_ids {
                        match t.revoke(id).await {
                            // Already gone, or already revoked: as good as revoked.
                            Ok(())
                            | Err(OpError::Refused {
                                status: 404 | 409, ..
                            }) => {}
                            Err(e) => {
                                last = Err(e);
                                break;
                            }
                        }
                    }
                    match last {
                        Ok(()) | Err(OpError::Changed) => {
                            bridge.borrow_mut().ack_revoke(key);
                            out.stored_any = true;
                        }
                        Err(OpError::Refused { message, .. } | OpError::NoRows(message)) => {
                            bridge.borrow_mut().nack(&op, &site_of(key), &message);
                        }
                        Err(OpError::Unreachable(e)) => {
                            out.unreachable = Some(e);
                            break 'passes;
                        }
                    }
                }
            }
        }
    }
    out.refused = desired.with(|want| bridge.borrow().refusals(want));
    out
}

/// What the screen shows of the decisions, looked at again before every request.
pub trait Desired {
    fn with<R>(&self, look: impl FnOnce(&HashMap<String, Disposition>) -> R) -> R;
}

impl<F: Fn() -> HashMap<String, Disposition>> Desired for F {
    fn with<R>(&self, look: impl FnOnce(&HashMap<String, Disposition>) -> R) -> R {
        look(&self())
    }
}

impl Desired for &RefCell<HashMap<String, Disposition>> {
    fn with<R>(&self, look: impl FnOnce(&HashMap<String, Disposition>) -> R) -> R {
        look(&self.borrow())
    }
}

#[cfg(test)]
mod tests;
