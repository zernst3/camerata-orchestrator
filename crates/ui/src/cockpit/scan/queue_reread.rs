//! The Queue reads the decision store again after Review has been open.
//!
//! Review writes its decisions straight to the store. The Queue works on a copy it read when the
//! results opened, so once Review has been open that copy may be behind: a row decided in Review
//! would be offered as Unresolved, and a group action would write a second decision over the
//! first and drop its reason. So the Queue waits, after every visit to Review, for one read.

use super::*;

/// Whether the Queue's copy of the decisions is behind the store, from the moment Review opens
/// until a read made after it closed has landed. `loaded` is the screen's own first read;
/// `reread` stores what the screen still holds and reads the store into it.
///
/// One read runs at a time, so an older answer never lands over a newer one. A visit that ends
/// while a read is out has that read followed by another.
pub(super) fn use_behind_after_review<F>(
    review_open: Signal<bool>,
    loaded: Signal<bool>,
    reread: impl Fn() -> F + Clone + 'static,
) -> Memo<bool>
where
    F: std::future::Future<Output = ()> + 'static,
{
    let mut was_open = use_signal(|| false);
    let mut visits = use_signal(|| 0_u32);
    let mut read_for = use_signal(|| 0_u32);
    let mut reading = use_signal(|| false);
    use_effect(move || {
        let open = review_open();
        if open != *was_open.peek() {
            was_open.set(open);
            if open {
                visits += 1;
            }
        }
    });
    use_effect(move || {
        let visit = visits();
        if review_open() || !loaded() || visit == *read_for.peek() || *reading.peek() {
            return;
        }
        reading.set(true);
        let reread = reread.clone();
        spawn(async move {
            loop {
                let visit = *visits.peek();
                // Review open again: what is decided in it is read when it closes.
                if visit == *read_for.peek() || *review_open.peek() {
                    break;
                }
                reread().await;
                read_for.set(visit);
            }
            reading.set(false);
        });
    });
    use_memo(move || visits() != read_for())
}

/// Read the store again after every write the one table makes (#1624): this screen counts, exports
/// and saves the draft from its own copy of the decisions. `writes` is the page's count of writes;
/// `reread` never counts one itself unless it stored something of this screen's, so the reading
/// ends.
///
/// One read runs at a time, and a write made while one is out is followed by another.
pub(super) fn use_reread_after_writes<F>(
    on: bool,
    writes: Signal<u32>,
    loaded: Signal<bool>,
    reread: impl Fn() -> F + Clone + 'static,
) where
    F: std::future::Future<Output = ()> + 'static,
{
    let mut read_for = use_signal(|| *writes.peek());
    let mut reading = use_signal(|| false);
    use_effect(move || {
        let now = writes();
        if !on || !loaded() || now == *read_for.peek() || *reading.peek() {
            return;
        }
        reading.set(true);
        let reread = reread.clone();
        spawn(async move {
            loop {
                let now = *writes.peek();
                if now == *read_for.peek() {
                    break;
                }
                reread().await;
                read_for.set(now);
            }
            reading.set(false);
        });
    });
}
