//! The door a jump to another finding goes through (#1137): find the row, show it, open its
//! group, read pages until it is held, and put the cursor on it. One function, so a test goes
//! through the same steps the lane does.

use std::time::Duration;

use camerata_api_types::review_view::{SitesPage, SITES_PAGE_SIZE};
use camerata_ui::review_source::ReviewSource;
use camerata_ui_core::tree::state::{SitesRequest, TreeIndex, TreeState};

use crate::toast::ToastKind;

/// Why a jump could not be made, in words for the reviewer.
pub(crate) struct JumpFail {
    pub kind: ToastKind,
    pub message: String,
    /// The row is not in this table: the button of the page it is under (#1624).
    pub elsewhere: Option<camerata_ui_core::triage::KindSurface>,
}

/// A change to the state, handed to the host to make.
pub(crate) type StateEdit<'e> = &'e mut dyn FnMut(&mut TreeState);

/// What the door touches. The state is reached through two closures so the lane's signal and a
/// test's plain value both work.
pub(crate) struct JumpHost<'a> {
    pub source: &'a dyn ReviewSource,
    pub index: &'a TreeIndex,
    pub snapshot: &'a dyn Fn() -> TreeState,
    pub edit: &'a dyn Fn(StateEdit<'_>),
    pub fetch: &'a dyn Fn(Vec<SitesRequest>),
    /// How long a read, or the wait for a first page, may take.
    pub limit: Duration,
}

fn fail(kind: ToastKind, message: impl Into<String>) -> JumpFail {
    JumpFail {
        kind,
        message: message.into(),
        elsewhere: None,
    }
}

/// The pages of `sub` still to read before the row `key` is held: those after the ones held. Each
/// read has the host's limit. Empty when the row is held; `Err` when the pages end without it, a
/// page cannot be read or a read takes too long. The first page is never read here: it is the
/// feed's read, waited for by the caller.
pub(crate) async fn pages_until_row(
    host: &JumpHost<'_>,
    state: &TreeState,
    sub: &str,
    key: &str,
) -> Result<Vec<SitesPage>, String> {
    if state.site(sub, key).is_some() {
        return Ok(Vec::new());
    }
    let mut next = state.loaded.get(sub).and_then(|l| l.next_cursor.clone());
    let mut pages = Vec::new();
    while let Some(cursor) = next.take() {
        let read = host.source.sites_page(sub, Some(&cursor), SITES_PAGE_SIZE);
        let page = tokio::time::timeout(host.limit, read)
            .await
            .map_err(|_| "A read took too long and was stopped.".to_string())?
            .map_err(|e| e.message)?;
        let found = page.rows.iter().any(|r| r.site_key == key);
        next = page.next_cursor.clone();
        pages.push(page);
        if found {
            return Ok(pages);
        }
    }
    Err("That row could not be loaded.".to_string())
}

/// Make the jump. On success the row is shown by the view, its group is open, it is held and the
/// cursor is on it.
pub(crate) async fn jump_to_site(
    host: &JumpHost<'_>,
    key: &str,
    rule_id: &str,
    node_id: &str,
) -> Result<(), JumpFail> {
    let row = super::locate_site_row(host.source, host.index, node_id, rule_id, key)
        .await
        .map_err(|m| {
            fail(
                ToastKind::Error,
                format!("Could not read the sites to find that row: {m}"),
            )
        })?
        .ok_or_else(|| fail(ToastKind::Info, "That row is not in the tree any more."))?;
    let sub = row.group_path.get(2).cloned().unwrap_or_default();
    // A row the tab, a chip or the search hides is shown first.
    let view = (host.snapshot)().view;
    // A row of another button's list has no place in this table: the host presses that button.
    if !view.is_over(&row) {
        let surface = camerata_ui_core::tree::views::surface_of_row(&row);
        return Err(JumpFail {
            kind: ToastKind::Info,
            message: format!("That row is under {}.", surface.label()),
            elsewhere: Some(surface),
        });
    }
    let (next_view, changed) = camerata_ui_core::tree::views::reveal(&view, &row);
    let mut requests = Vec::new();
    (host.edit)(&mut |st| {
        if changed {
            st.set_view(next_view.clone());
        }
        requests = st.open_path(host.index, &sub);
    });
    (host.fetch)(requests);
    // The first page is the feed's read (it may be in line, out or in the batch being held):
    // wait for it, so it cannot arrive later and be read twice. A refresh that is on is waited
    // for too: pages read now would be taken as its own and could end it early.
    let mut waited = Duration::ZERO;
    let step = Duration::from_millis(50);
    while !(host.snapshot)()
        .loaded
        .get(&sub)
        .is_some_and(|l| l.first_page_in && !l.rereading())
    {
        if waited >= host.limit {
            return Err(fail(
                ToastKind::Error,
                "Could not open that row: its group took too long to read.",
            ));
        }
        tokio::time::sleep(step).await;
        waited += step;
    }
    let held = (host.snapshot)();
    // The pages are read under this epoch: across a write they only add rows.
    let epoch = held.loaded.get(&sub).map_or(0, |l| l.epoch);
    let pages = pages_until_row(host, &held, &sub, key)
        .await
        .map_err(|m| fail(ToastKind::Error, format!("Could not open that row: {m}")))?;
    (host.edit)(&mut |st| {
        for page in &pages {
            st.apply_page_for(page, epoch);
        }
        st.focus_site(&sub, key);
    });
    Ok(())
}

#[cfg(test)]
mod tests;
