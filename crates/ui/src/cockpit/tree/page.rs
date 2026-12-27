//! What the one table has on the Inspection page that a table mounted alone has not (#1624,
//! #1592): the Engine Check sample and the escalation line as filters of it, its scroll kept
//! while another button is on, and the way back to Unresolved for a row decided long ago.

use std::collections::BTreeSet;
use std::sync::Arc;

use camerata_api_types::review_view::{QueueView, SiteRow};
use camerata_ui::review_io::{ReviewApi, ReviewWrites, WaitingDecisions};
use camerata_ui::review_source::{ReviewSource, ReviewSourceError};
use camerata_ui_core::latest_read::LatestReads;
use camerata_ui_core::tree::state::{TreeIndex, TreeState};
use camerata_ui_core::tree::views::Chip;
use dioxus::prelude::*;

use super::super::one_table::{sampled_keys, EngineChip, ReviewPage};
use super::{ShellRefresh, TREE_REGION_ID};

/// The keys of the sampled rows, once they are read.
pub(super) type Sample = Option<Arc<BTreeSet<String>>>;

/// The Engine Check sample, read when the table mounts and again after every write (a ruling can
/// add a second look). `None` on a table mounted alone, and while it is not read.
pub(super) fn use_sample(
    api: ReviewApi,
    refresh: Option<ShellRefresh>,
    page: Option<ReviewPage>,
) -> Signal<Sample> {
    let mut sample = use_signal(|| Sample::None);
    let reads = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(LatestReads::default())));
    use_effect(move || {
        if let Some(r) = refresh {
            let _ = r.0.read();
        }
        // The check is off, or the shell has not said yet: there is nothing to read.
        if page.and_then(|p| *p.sampled.read()).is_none() {
            return;
        }
        let (api, reads) = (api.clone(), reads.clone());
        let ticket = reads.borrow_mut().ask("sample");
        spawn(async move {
            // A sample that cannot be read leaves the filter as it was: the pane says why.
            let answer = api.reads.engine_check().await;
            if !reads.borrow().is_latest(&ticket) {
                return;
            }
            if let Ok(lane) = answer {
                let keys = sampled_keys(&lane);
                if sample.peek().as_ref() != Some(&keys) {
                    sample.set(Some(keys));
                }
            }
        });
    });
    sample
}

/// The Engine Check filter as the toolbar draws it: its number is the rows of the sample the
/// table is over, and the engine's own number until the rows are read.
pub(super) fn engine_chip(
    page: Option<ReviewPage>,
    sample: &Sample,
    state: &TreeState,
) -> Option<EngineChip> {
    let drawn = (*page?.sampled.read())?;
    let count = match sample {
        Some(keys) => state
            .loaded
            .values()
            .flat_map(|l| l.rows.iter())
            .filter(|r| state.view.is_over(r) && keys.contains(&r.site_key))
            .count(),
        None => drawn,
    };
    Some(EngineChip {
        on: state.view.engine_check.is_some(),
        count,
    })
}

/// The escalation line and its rows, read while one of its two filters is on and again after
/// every write.
pub(super) fn use_escalation(
    api: ReviewApi,
    refresh: Option<ShellRefresh>,
    page: Option<ReviewPage>,
    state: Signal<TreeState>,
) -> Signal<Option<QueueView>> {
    let mut view = use_signal(|| Option::<QueueView>::None);
    let reads = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(LatestReads::default())));
    let wanted = use_memo(move || {
        let chips = &state.read().view.chips;
        page.is_some() && (chips.contains(&Chip::Escalated) || chips.contains(&Chip::Candidate))
    });
    use_effect(move || {
        if let Some(r) = refresh {
            let _ = r.0.read();
        }
        if !wanted() {
            return;
        }
        let (api, reads) = (api.clone(), reads.clone());
        let ticket = reads.borrow_mut().ask("escalation");
        spawn(async move {
            let answer = super::super::queue::read_queue(&*api.reads).await;
            if reads.borrow().is_latest(&ticket) {
                if let Ok(read) = answer {
                    view.set(Some(read));
                }
            }
        });
    });
    use_effect(move || {
        if !wanted() && view.peek().is_some() {
            view.set(None);
        }
    });
    view
}

/// Sends the two scroll offsets of the table (its own box's and the page's) whenever they rest,
/// for as long as the table is on the page. It starts by scrolling to `__FROM__`: the rows are drawn
/// after the table mounts, so it tries until the box is long enough and stays so.
///
/// The place is in the script and is not sent to it. `dioxus.recv()` of the liveview build looks for
/// its message once, 50 ms after it is asked, and never stops looking: one that is later than that
/// freezes the page for good.
const SCROLL_JS: &str = r#"
const REGION = '__REGION__';
const inner = () => {
  const region = document.getElementById(REGION);
  if (!region) return null;
  for (const el of region.querySelectorAll('.review-table, .review-table *')) {
    if (el.scrollHeight > el.clientHeight + 1 && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) return el;
    if (el.nodeName === 'TABLE') break;
  }
  return null;
};
const [top, page] = __FROM__;
// The page can be a moment behind the app that asks: the table's box is waited for.
for (let i = 0; i < 100 && !document.getElementById(REGION); i += 1) await new Promise(r => setTimeout(r, 50));
const outer = () => {
  let el = document.getElementById(REGION);
  while (el && el !== document.body) {
    if (/(auto|scroll)/.test(getComputedStyle(el).overflowY) && el.scrollHeight > el.clientHeight + 1) return el;
    el = el.parentElement;
  }
  return document.scrollingElement;
};
if (top > 0 || page > 0) {
  // The rows come in steps, and a table that is short for a moment takes the place away again: it
  // counts once it has held for half a second. The reviewer's own hand on the page ends it.
  let held = 0;
  let theirs = false;
  const hands = ['wheel', 'pointerdown', 'touchstart', 'keydown'];
  const stop = () => { theirs = true; };
  for (const h of hands) window.addEventListener(h, stop, { capture: true, passive: true });
  for (let i = 0; i < 200 && held < 10 && !theirs && document.getElementById(REGION); i += 1) {
    const box = inner();
    const around = outer();
    if (box) box.scrollTop = top;
    if (around) around.scrollTop = page;
    const there = (!box ? top === 0 : Math.abs(box.scrollTop - top) < 2) && (!around || Math.abs(around.scrollTop - page) < 2);
    held = there ? held + 1 : 0;
    await new Promise(r => setTimeout(r, 50));
  }
  for (const h of hands) window.removeEventListener(h, stop, { capture: true });
}
let last = [top, page];
while (document.getElementById(REGION)) {
  const box = inner();
  const around = outer();
  const now = [box ? box.scrollTop : 0, around ? around.scrollTop : 0];
  if (now[0] !== last[0] || now[1] !== last[1]) { last = now; dioxus.send(now); }
  await new Promise(r => setTimeout(r, 120));
}
"#;

/// Keep how far down the table was scrolled, and put it back when the table mounts again. It
/// starts when the table is drawn (`drawn`) and not when the component mounts: while the tree is
/// still read there is no table on the page, and a script that watches one would end at once and
/// keep nothing.
pub(super) fn use_kept_scroll(mut scroll: Signal<(f64, f64)>, drawn: Memo<bool>) {
    use_effect(move || {
        if !drawn() {
            return;
        }
        let from = *scroll.peek();
        spawn(async move {
            let script = SCROLL_JS
                .replace("__REGION__", TREE_REGION_ID)
                .replace("__FROM__", &format!("[{}, {}]", from.0, from.1));
            let mut eval = dioxus::document::eval(&script);
            while let Ok(at) = eval.recv::<(f64, f64)>().await {
                scroll.set(at);
            }
        });
    });
}

/// How many live records of one row are taken back at most: a row decided again and again keeps
/// every record it had.
const RECORDS_AT_MOST: usize = 50;

/// Move a decided row back to Unresolved: take back the record that decides it, and every earlier
/// record that would decide it again once that one is gone. A record a group decision wrote on the
/// row is taken back on this row only. Nothing is deleted: the records stay, marked.
///
/// A decision that `waiting` still has is dropped there. An undo the server does not answer waits
/// there too, and takes back what is on the row when it is sent.
///
/// `Ok` holds how many records were taken back.
pub(crate) async fn back_to_unresolved(
    reads: &dyn ReviewSource,
    writes: &dyn ReviewWrites,
    waiting: Option<&dyn WaitingDecisions>,
    index: &TreeIndex,
    row: &SiteRow,
) -> Result<usize, ReviewSourceError> {
    let waits = |key: &str| waiting.filter(|w| w.rows().rows.contains_key(key));
    if let Some(waiting) = waits(&row.site_key) {
        waiting.unresolve(&row.site_key);
        return Ok(1);
    }
    let mut now = row.decision.clone();
    let mut done = 0;
    let mut last = None;
    while let Some(decision) = now {
        if last.as_ref() == Some(&decision.id) || done == RECORDS_AT_MOST {
            return Err(ReviewSourceError::refused(format!(
                "The decision on {}:{} could not be taken back. Read the page again and retry.",
                row.path, row.line
            )));
        }
        writes.revoke_decision(&decision.id).await?;
        done += 1;
        last = Some(decision.id);
        if waits(&row.site_key).is_some() {
            break;
        }
        let node = row.group_path.last().cloned().unwrap_or_default();
        now = super::locate_site_row(reads, index, &node, &row.rule_id, &row.site_key)
            .await
            .map_err(ReviewSourceError::refused)?
            .and_then(|r| r.decision);
    }
    Ok(done)
}
