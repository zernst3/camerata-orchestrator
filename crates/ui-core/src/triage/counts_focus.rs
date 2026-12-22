use super::*;
use camerata_api_types::review_view::{ReviewCounts, RowStanding};

/// The framework-agnostic onboarding-triage state machine. Owns the finding -> disposition map
/// plus the currently-viewed triage table, and exposes the pure transitions + derivations the
/// Dioxus layer drives (hooks/table/toast stay OUTSIDE; the mutation happens INSIDE). Extracted
/// verbatim from the scan adapter's onclick handlers + inline filter/sort.
pub struct TriageModel {
    pub dispositions: HashMap<String, Disposition>,
    pub triage_view: TriageState,
}

impl TriageModel {
    pub fn new() -> Self {
        Self {
            dispositions: HashMap::new(),
            triage_view: TriageState::Unresolved,
        }
    }

    /// The disposition state for a finding under this model's map (Unresolved when absent).
    pub fn state_of(&self, f: &FindingView) -> TriageState {
        finding_state(&self.dispositions, f)
    }

    /// Move each finding to `state` (its bucket/reason are left as-is / defaulted on insert).
    pub fn move_to(&mut self, findings: &[FindingView], state: TriageState) {
        for f in findings {
            self.dispositions.entry(finding_key(f)).or_default().state = state;
        }
    }

    /// CONFIRM each finding: "I read this, it is real, it ships in the report."
    ///
    /// Takes NO reason, deliberately, and that asymmetry is the point. `Ignored` and
    /// `FalsePositive` require one because each makes a claim BEYOND the finding — that the
    /// risk is acceptable, or that the tool was wrong — and the report has to be able to say
    /// why. Confirming makes no claim beyond the finding; the finding already states its own
    /// case, with its evidence, its citation and its severity. Demanding a sentence to agree
    /// with it would tax the majority outcome of every audit for no audit trail gained.
    ///
    /// Deliberately a thin wrapper over [`TriageModel::move_to`] rather than a second write
    /// path, so an existing reason/bucket on the disposition is left exactly as `move_to`
    /// leaves it (confirming does not erase the history of how the row got here, and nothing
    /// renders a `Confirmed` row's reason).
    pub fn confirm(&mut self, findings: &[FindingView]) {
        self.move_to(findings, TriageState::Confirmed);
    }

    /// Ignore each finding: set state = Ignored AND record the (required) reason together, so a
    /// durable ignore never lands without its baseline-recorded reason.
    pub fn ignore(&mut self, findings: &[FindingView], reason: &str) {
        for f in findings {
            let e = self.dispositions.entry(finding_key(f)).or_default();
            e.state = TriageState::Ignored;
            e.reason = reason.to_string();
        }
    }

    /// Mark each finding as a FALSE POSITIVE: set state = FalsePositive AND record the
    /// (required) reason together — mirrors `ignore`'s require-reason invariant. The reason
    /// is the audit trail (why the tool was wrong) and feeds the report's methodology count
    /// ("N dispositioned as false positives by the auditor and excluded"). Unlike `ignore`,
    /// this disposition is a Process-time NO-OP: it never reaches the baseline and never
    /// files a ticket (see the Process handler in `cockpit/scan.rs`).
    pub fn mark_false_positive(&mut self, findings: &[FindingView], reason: &str) {
        for f in findings {
            let e = self.dispositions.entry(finding_key(f)).or_default();
            e.state = TriageState::FalsePositive;
            e.reason = reason.to_string();
        }
    }

    /// Mark each finding as MERGED into another: set state = MergedInto AND record the
    /// (required) reason together, mirroring `ignore`'s require-reason invariant. The target
    /// site is not held here (see [`TriageState::MergedInto`]): the server stores it with the
    /// decision when the merge route is called.
    pub fn merge(&mut self, findings: &[FindingView], reason: &str) {
        for f in findings {
            let e = self.dispositions.entry(finding_key(f)).or_default();
            e.state = TriageState::MergedInto;
            e.reason = reason.to_string();
        }
    }

    /// Bucket each tech-debt finding (resolve later / now). Leaves the state unchanged; only the
    /// Bucket flag moves.
    pub fn set_bucket(&mut self, findings: &[FindingView], bucket: TechDebtBucket) {
        for f in findings {
            self.dispositions.entry(finding_key(f)).or_default().bucket = bucket;
        }
    }

    /// The findings visible in the current `triage_view`: the QUEUE rows (see
    /// [`kind_surface`]) in that disposition, in the curated default order
    /// ([`queue_sort_key`]).
    ///
    /// The kind filter is load-bearing, not cosmetic. An informational row asserts nothing is
    /// wrong: it has no site to dispose and no severity worth showing, so leaving it here made
    /// a compliment compete with a critical injection finding for the curator's attention AND
    /// parked it as Unresolved forever, which the Process gate blocks on. Informational rows
    /// are served by [`findings_on_surface`] instead.
    pub fn visible(&self, findings: &[FindingView]) -> Vec<FindingView> {
        let mut out: Vec<FindingView> = findings
            .iter()
            .filter(|f| kind_surface(f) == KindSurface::Queue)
            .filter(|f| self.state_of(f) == self.triage_view)
            .cloned()
            .collect();
        out.sort_by_key(queue_sort_key);
        out
    }

    /// [`Self::counts`] split by repo: one entry per repo that has a row in `findings`, sorted by
    /// repo name. The sum of the entries is `counts(findings)`. A multi-repo scan shows these
    /// beside the project total so a reviewer sees which service still has work in it.
    pub fn counts_by_repo(&self, findings: &[FindingView]) -> Vec<(String, TriageCounts)> {
        let mut repos: Vec<String> = findings.iter().map(|f| f.repo.clone()).collect();
        repos.sort();
        repos.dedup();
        repos
            .into_iter()
            .map(|repo| {
                let rows: Vec<FindingView> = findings
                    .iter()
                    .filter(|f| f.repo == repo)
                    .cloned()
                    .collect();
                let counts = self.counts(&rows);
                (repo, counts)
            })
            .collect()
    }

    /// Where the review of `findings` (every row of the inspection) stands: the count Review reads
    /// too ([`ReviewCounts::tally`], #1716), so the two screens name one number. The rows that
    /// need no decision are counted apart.
    pub fn progress(&self, findings: &[FindingView]) -> TriageCounts {
        ReviewCounts::tally(
            findings
                .iter()
                .map(|f| (f.kind.as_ref(), standing_of(self.state_of(f)))),
        )
        .into()
    }

    /// Tally every disposition over `findings` — see [`TriageCounts`].
    ///
    /// `findings` must already be the QUEUE row set ([`findings_on_surface`] with
    /// [`KindSurface::Queue`]). An informational row has no disposition and no table in which
    /// to acquire one, so counting it here parks it as `Unresolved` forever and the Process
    /// gate blocks on a row saying the codebase is CORRECT — the live bug step 1 fixed. The
    /// filter deliberately lives at the call site rather than inside this loop: this function
    /// is also how a single triage table's own tally is taken, and silently re-filtering its
    /// input would make those two uses disagree.
    pub fn counts(&self, findings: &[FindingView]) -> TriageCounts {
        let mut counts = TriageCounts::default();
        for f in findings {
            match self.state_of(f) {
                TriageState::Unresolved => counts.unresolved += 1,
                TriageState::Confirmed => counts.confirmed += 1,
                TriageState::Ignored => counts.ignored += 1,
                TriageState::TechDebt => counts.tech_debt += 1,
                TriageState::FalsePositive => counts.false_positive += 1,
                TriageState::MergedInto => counts.merged += 1,
            }
        }
        counts
    }
}

/// The per-disposition tally over one finding set: the sub-tab counts, and everything the
/// Process gate decides from.
///
/// A named struct rather than the tuple this used to be, because the tuple was already at four
/// positionally-identical `usize`s and `Confirmed` would have made five. The two readings a
/// caller actually wants — "is the curator done" and "is there anything to commit" — are
/// methods here rather than inline arithmetic at the call site, so the gate's rule is stated
/// once and unit-tested once.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct TriageCounts {
    pub unresolved: usize,
    pub confirmed: usize,
    pub ignored: usize,
    pub tech_debt: usize,
    pub false_positive: usize,
    /// Rows merged into another row. Decided, so never outstanding; not a triage table (see
    /// [`TriageState::MergedInto`]).
    pub merged: usize,
    /// Rows that need no decision (#1716). In no other count, the total included.
    pub no_decision: usize,
}

/// A table's state as the shared count reads it.
fn standing_of(state: TriageState) -> RowStanding {
    match state {
        TriageState::Unresolved => RowStanding::Undecided,
        TriageState::Confirmed => RowStanding::Confirmed,
        TriageState::Ignored => RowStanding::Ignored,
        TriageState::FalsePositive => RowStanding::FalsePositive,
        TriageState::TechDebt => RowStanding::TechDebt,
        TriageState::MergedInto => RowStanding::Merged,
    }
}

impl From<ReviewCounts> for TriageCounts {
    fn from(c: ReviewCounts) -> Self {
        Self {
            unresolved: c.unresolved,
            confirmed: c.confirmed,
            ignored: c.ignored,
            tech_debt: c.tech_debt,
            false_positive: c.false_positive,
            merged: c.merged,
            no_decision: c.no_decision,
        }
    }
}

impl TriageCounts {
    /// This tally's count for one disposition — so the sub-tab loop can read
    /// [`TriageState::all`] and ask for each, instead of a five-arm match that could drift
    /// from the enum.
    pub fn of(self, state: TriageState) -> usize {
        match state {
            TriageState::Unresolved => self.unresolved,
            TriageState::Confirmed => self.confirmed,
            TriageState::Ignored => self.ignored,
            TriageState::TechDebt => self.tech_debt,
            TriageState::FalsePositive => self.false_positive,
            TriageState::MergedInto => self.merged,
        }
    }

    /// Every row counted.
    pub fn total(self) -> usize {
        self.unresolved
            + self.confirmed
            + self.ignored
            + self.tech_debt
            + self.false_positive
            + self.merged
    }

    /// Rows the curator has NOT decided yet — the ONLY thing the Process gate blocks on.
    ///
    /// Reads [`TriageState::is_decided`] over the whole vocabulary rather than returning
    /// `self.unresolved` directly, so a future disposition is outstanding or not according to
    /// the enum's own answer and never because this function forgot about it.
    pub fn outstanding(self) -> usize {
        TriageState::all()
            .into_iter()
            .filter(|s| !s.is_decided())
            .map(|s| self.of(s))
            .sum()
    }

    /// Whether Process has anything to DO.
    ///
    /// Only `Ignored` (baseline waivers) and `TechDebt` (tickets) commit anything server-side.
    /// `Confirmed` and `FalsePositive` are both client-local by design, so a queue made
    /// entirely of them is fully triaged AND has nothing to process — which is why the gate
    /// needs this as a separate question from [`TriageCounts::outstanding`].
    pub fn has_committable_work(self) -> bool {
        self.ignored > 0 || self.tech_debt > 0
    }

    /// Whether the Process button may be enabled: nothing outstanding, and something to commit.
    pub fn can_process(self) -> bool {
        self.outstanding() == 0 && self.has_committable_work()
    }
}

impl Default for TriageModel {
    fn default() -> Self {
        Self::new()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// THE DOCKED DETAIL PANE: row focus, keystroke scoping, undo (design §2, §13 Q5)
// ─────────────────────────────────────────────────────────────────────────────
//
// A note on chorale, because the design document is wrong about it and the wrong version is
// what a future reader will find first. Design §13's dependency check recorded
// `detail_renderer` / `set_detail_column_enabled` / `detail_column_enabled` as "the docked
// pane" in chorale. They are not. `detail_renderer` is an EXPANDABLE INLINE ROW DETAIL:
// `chorale-dioxus` renders it as `<tr class="chorale-detail-panel"><td colspan=N>…</td></tr>`
// directly beneath its parent row (`detail_panel_tr`, components.rs:1998), with a chevron
// column to expand it. That is a different thing from a pane docked beside the table, and it
// does not deliver the gesture this step exists for: an inline panel pushes every row below
// it down the page, so cursor-down-read-decide would reflow the table under the cursor on
// every move. So the pane is built in Camerata. This mirrors step 2's finding that the
// group-header "content hook" in the same dependency check was also not one.
//
// What chorale DOES give, and what these types are shaped around, is the ordered list of rows
// it is actually showing: `chorale_core::visible_grouped_view` is public and returns the
// post-filter, post-sort, post-COLLAPSE sequence. Expressing focus as a position in that list
// is what makes "focus survives a re-sort" and "focus survives a collapse" one rule instead of
// two features.

/// Which way an arrow key moves the row cursor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FocusMove {
    Up,
    Down,
}

/// THE ROW CURSOR: which Queue row the docked detail pane is describing.
///
/// Anchored to the row's [`finding_key`] and NOT to its index, with the index kept only as
/// the fallback for when that key is gone. That one choice answers both coexistence
/// questions this step had to settle:
///
/// * **A re-sort** permutes the visible list without removing anything, so the focused key is
///   still there and the same finding stays focused at its new position. An index-anchored
///   cursor would silently re-point at whatever row landed under it, and the pane would start
///   describing a different finding without the curator touching anything — the worst
///   possible failure for a surface whose entire job is "read this, then press a key".
/// * **A collapse, a filter, or the disposition itself** removes the focused row from the
///   list. Then the index is the honest fallback: focus clamps to the row that took the
///   vacated position (or to the last row, when the tail went away). For the disposition case
///   that IS the burn-down gesture — decide the row, and its successor is already focused.
///
/// Every method is pure and returns a new cursor; nothing here mutates, so the adapter can
/// resolve the cursor against the current frame's row list during render without writing to a
/// signal mid-render.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct RowCursor {
    /// The focused row's [`finding_key`]. `None` before anything is focused, and after the
    /// view empties.
    key: Option<String>,
    /// The focused row's position the last time this cursor was resolved. The fallback anchor
    /// when `key` is no longer on screen.
    index: usize,
}

/// The key of the finding the cursor is ON right now: the stored cursor resolved against the rows
/// currently on screen, so it is never a key that has left the table (a decided row) and never
/// `None` while any row is visible. Every reader of "the focused finding" (the pane, the context
/// request, a re-cut of the table) asks this one function, not the stored key.
pub fn focused_key(cursor: &RowCursor, visible: &[String]) -> Option<String> {
    cursor.resolve(visible).key().map(str::to_string)
}

impl RowCursor {
    /// A cursor focused on nothing. The first [`RowCursor::resolve`] against a non-empty list
    /// lands it on the first row.
    pub fn new() -> Self {
        Self::default()
    }

    /// A cursor aimed at a specific row — what a row CLICK produces, so the mouse and the
    /// keyboard drive one cursor rather than two competing ones. If that key turns out not to
    /// be on screen, [`RowCursor::resolve`] applies the usual clamp.
    pub fn focused_on(key: impl Into<String>) -> Self {
        Self {
            key: Some(key.into()),
            index: 0,
        }
    }

    /// The focused row's key, or `None` when nothing is focused.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// The focused row's position in the list this cursor was last resolved against.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Re-anchor against the rows currently on screen, in the order they are on screen.
    ///
    /// `visible` is the list of [`finding_key`]s for chorale's own
    /// [`visible_grouped_view`](https://docs.rs/chorale-core) data rows, so EVERY table
    /// operation — manual re-sort, column filter, group collapse, the disposition removing
    /// the row — reaches the cursor as a change to this one argument, and is answered by this
    /// one function.
    ///
    /// Total: an empty list yields an unfocused cursor, and a cursor is never left pointing at
    /// a key that is not in `visible`.
    pub fn resolve(&self, visible: &[String]) -> Self {
        if visible.is_empty() {
            return Self {
                key: None,
                index: 0,
            };
        }
        if let Some(k) = self.key.as_deref() {
            if let Some(pos) = visible.iter().position(|v| v == k) {
                return Self {
                    key: Some(k.to_string()),
                    index: pos,
                };
            }
        }
        // Either nothing was focused, or the focused row is gone (collapsed, filtered, or
        // dispositioned out of this table). Take whatever now occupies its index, clamped.
        let idx = self.index.min(visible.len() - 1);
        Self {
            key: Some(visible[idx].clone()),
            index: idx,
        }
    }

    /// Move one row in `dir`, CLAMPED at both ends.
    ///
    /// Deliberately no wrap-around. At 400 rows a held cursor-down that silently restarts at
    /// the top is indistinguishable from one that has stopped, and the curator would re-review
    /// rows believing he was making progress. Resolves first, so moving from a stale cursor
    /// starts from a real on-screen position.
    pub fn moved(&self, visible: &[String], dir: FocusMove) -> Self {
        let here = self.resolve(visible);
        if visible.is_empty() {
            return here;
        }
        let idx = match dir {
            FocusMove::Up => here.index.saturating_sub(1),
            FocusMove::Down => (here.index + 1).min(visible.len() - 1),
        };
        Self {
            key: Some(visible[idx].clone()),
            index: idx,
        }
    }
}
