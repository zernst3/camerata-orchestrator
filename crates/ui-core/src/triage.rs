//! Onboarding-triage state machine, extracted from the Dioxus scan adapter (RUST-HEADLESS-CORE-1).
//!
//! This module owns the PURE triage model: the data shapes (`FindingView`, `Disposition`), the
//! stable-identity + state-derivation helpers (`finding_key`, `finding_state`), and the
//! framework-agnostic state machine (`TriageModel`) that the Dioxus layer drives. The adapter
//! keeps the reactive signals, the chorale table effects, the toasts, and the rsx; every pure
//! transition + derivation lives here and is unit-tested with no VirtualDom.
//!
//! The architect moves each finding between five tables (Unresolved / Confirmed / Ignored /
//! Tech debt / False positive) until nothing is Unresolved, then buckets the tech-debt findings
//! (resolve later / now). This is LOCAL triage state — the backend commit (baseline waiver /
//! ticket / dev-engine import) happens at Process, not on each move. False positive and
//! Confirmed are the odd ones out: neither is committed anywhere — see
//! `TriageState::FalsePositive`'s and `TriageState::Confirmed`'s doc comments.

use std::collections::{HashMap, HashSet};

mod counts_focus;
mod labels;
mod pane;
mod surface;
#[cfg(test)]
mod tests_a;
#[cfg(test)]
mod tests_b;
#[cfg(test)]
mod tests_c;

pub use counts_focus::*;
pub use labels::*;
pub use pane::*;
pub use surface::*;

/// Where a finding sits in onboarding triage. The architect moves each finding between these
/// FIVE tables (a single-select switches the view) until nothing is Unresolved; then the
/// ignored and tech-debt buckets are processed. This is LOCAL triage state — the backend
/// commit (baseline waiver / ticket / dev-engine import) happens at Process, not on each move.
///
/// `FalsePositive` is NOT "accepted risk" like `Ignored` — it means the tool was WRONG. It
/// never reaches the baseline and never files a ticket; at Process it is a pure client-local
/// no-op (see the Process handler in `cockpit/scan.rs`), counted once in the report's
/// Methodology section and otherwise excluded entirely. Durably suppressing a false positive
/// via the baseline would be exactly the invisible, reasonless-waiver hole the require-reason
/// baseline invariant prevents — if the same code trips again next scan, that is correct: the
/// reviewer re-judges it fresh.
///
/// ## Why the variant order is the switcher order
///
/// [`TriageState::all`] is the single source of the sub-tab order, so the declaration order
/// here IS what the curator sees: Unresolved, Confirmed, Ignored, Tech debt, False positive.
/// Nothing on the wire depends on it (serde writes unit variants by NAME), so reordering is a
/// presentation change only.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, serde::Serialize, serde::Deserialize)]
pub enum TriageState {
    #[default]
    Unresolved,
    /// THE AFFIRMATIVE DISPOSITION (design §3/§4, Pass 2 step 3): the curator read this
    /// finding, judged it REAL, and it ships in the report as a live finding.
    ///
    /// ### The defect this closes
    ///
    /// Before it existed, every exit from `Unresolved` was a way of NOT shipping a row:
    /// `Ignored` accepts the risk and baselines it, `TechDebt` defers the fix to a ticket,
    /// `FalsePositive` excludes it from the report entirely. So the only way to keep a finding
    /// LIVE was to leave it undecided — which meant `Unresolved` was doing double duty as both
    /// "not yet looked at" and "confirmed and shipping", and the system could not tell those
    /// apart. The product's first promise is that one person reads every finding and signs;
    /// this is the variant that puts data behind it. It is also the MAJORITY outcome of an
    /// audit, which is why it is the gesture that costs the least (one click, no reason).
    ///
    /// ### What it is not
    ///
    /// It is not a schedule and it is not an acceptance. The export gives a `Confirmed`
    /// finding the same severity-derived action bucket an open one gets and still counts it as
    /// outstanding work — see `camerata_server::report_export::Disposition::Confirmed`.
    ///
    /// ### Scope
    ///
    /// LOCAL, exactly like `FalsePositive` (owner's Q2 ruling, 2026-10-12): it lives in the
    /// auto-saved draft, the report export reads it out of the disposition map, and Process
    /// commits NOTHING for it. A durable per-finding record across engagements is a real
    /// backend surface and Pass 2 does not invent one as a side effect of a UI build.
    Confirmed,
    Ignored,
    TechDebt,
    FalsePositive,
    /// MERGED INTO ANOTHER FINDING (review-tree design 5.1, WO8): the curator ruled this row the
    /// same problem as another row. The row is kept and exports with a pointer ("Merged into
    /// <target>"); nothing is deleted.
    ///
    /// ### Where the target lives
    ///
    /// Not here. This enum is `Copy` and a disposition holds only a state, a reason and a bucket;
    /// the target site is stored by the server with the decision
    /// (`DecisionState::MergedInto(target)`, written by `POST /api/projects/:id/merge`). The
    /// screen's state names the row as merged; the server's record says into what.
    ///
    /// ### Why it is not one of [`TriageState::all`]
    ///
    /// `all()` is the set of triage TABLES a row is filed into by a gesture on the row. A merge
    /// is not filed into a table: it needs a second site, picked on the merge screen, so there is
    /// no table to put it in. It is decided (the Process gate does not block on it), needs a
    /// reason (it claims the two rows are one problem) and has no hotkey.
    MergedInto,
}

/// The names serde writes for the variants (unit variants are written by NAME), for reading a
/// draft leniently ([`crate::lenient`]). A test pins this to what serde actually writes.
impl crate::lenient::WireEnum for TriageState {
    fn from_wire(name: &str) -> Option<Self> {
        // `MergedInto` is not one of the tables ([`TriageState::all`]) but a draft may name it.
        Self::all()
            .into_iter()
            .chain([Self::MergedInto])
            .find(|s| s.wire_name() == name)
    }
}

impl TriageState {
    fn wire_name(self) -> &'static str {
        match self {
            Self::Unresolved => "Unresolved",
            Self::Confirmed => "Confirmed",
            Self::Ignored => "Ignored",
            Self::TechDebt => "TechDebt",
            Self::FalsePositive => "FalsePositive",
            Self::MergedInto => "MergedInto",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unresolved => "Unresolved",
            Self::Confirmed => "Confirmed",
            Self::Ignored => "Ignored",
            Self::TechDebt => "Tech debt",
            Self::FalsePositive => "False positive",
            Self::MergedInto => "Merged",
        }
    }

    /// The five triage tables in sub-tab order (Unresolved is the landing table and always
    /// first; Confirmed sits next to it because it is the common exit from it).
    ///
    /// Named once so the switcher, the tally and the tests cannot enumerate a different set —
    /// a sixth disposition added without a tab would be invisible, and a tab whose state the
    /// tally skips would show a permanent zero.
    pub fn all() -> [TriageState; 5] {
        [
            Self::Unresolved,
            Self::Confirmed,
            Self::Ignored,
            Self::TechDebt,
            Self::FalsePositive,
        ]
    }

    /// Whether the curator has DECIDED this row.
    ///
    /// This is the Process gate's question, and the reason `Confirmed` had to exist: the gate
    /// blocks on rows nobody has decided, and a confirmed finding is decided — it is simply
    /// decided to be real. Every state except `Unresolved` is a decision, so the gate's
    /// blocking count is exactly the `Unresolved` tally (see [`TriageCounts::outstanding`]).
    pub fn is_decided(self) -> bool {
        !matches!(self, Self::Unresolved)
    }

    /// Whether moving a row HERE requires a recorded reason.
    ///
    /// `Ignored` and `FalsePositive` do, and for the same underlying cause: each makes a
    /// claim BEYOND the finding — that the risk is accepted, or that the tool was wrong — and
    /// the report has to be able to say why. `Confirmed` and `TechDebt` do not: confirming
    /// agrees with a finding that already states its own case, and tech debt schedules it
    /// rather than disputing it. See [`TriageModel::confirm`]'s doc for the long form.
    ///
    /// Named once, here, because three call sites now enforce it — the per-row buttons, the
    /// bulk bar, and (since the detail pane) the keyboard. The keyboard is the one where
    /// dropping it would be cheapest and least visible, which is exactly why the rule is the
    /// enum's own answer rather than a condition repeated at each gesture.
    pub fn requires_reason(self) -> bool {
        // A merge claims two rows are one problem, and the report has to say why.
        matches!(self, Self::Ignored | Self::FalsePositive | Self::MergedInto)
    }

    /// Whether the same decision on a group needs one: every one but Confirm
    /// ([`camerata_api_types::decisions::DecisionState::group_needs_reason`]).
    pub fn group_requires_reason(self) -> bool {
        !matches!(self, Self::Confirmed)
    }
}

/// Which tech-debt bucket a finding is in: resolve LATER (file a tracked ticket) or NOW (pull
/// into the dev engine as the first story). Only meaningful when state == TechDebt.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum TechDebtBucket {
    Later,
    Now,
}

/// One finding's triage disposition: its table, the (required) ignore reason, and its
/// tech-debt bucket. Absence from the dispositions map == Unresolved with defaults.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Disposition {
    pub state: TriageState,
    pub reason: String,
    pub bucket: TechDebtBucket,
}

impl Default for Disposition {
    fn default() -> Self {
        Self {
            state: TriageState::Unresolved,
            reason: String::new(),
            bucket: TechDebtBucket::Later,
        }
    }
}

/// The `captures` key holding a row's review flags (a JSON array of strings), written by the
/// detail and fix stages when a wording check failed and the best text shipped anyway. The same
/// string as `camerata_server::review_flags::REVIEW_FLAGS_CAPTURE`; a server test pins that.
pub const REVIEW_FLAGS_CAPTURE: &str = "review_flags";

/// The review flags on a row, sorted and without repeats, by the names they are stored under; a
/// screen shows them in words ([`camerata_api_types::flag_words`])
/// (`precondition_added`, `unverified_name:src/a.rs`, `fix_ungrounded`, ...). Empty when the row
/// has none or the capture cannot be read.
pub fn review_flags_of(f: &FindingView) -> Vec<String> {
    let mut flags: Vec<String> = f
        .captures
        .get(REVIEW_FLAGS_CAPTURE)
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
        .unwrap_or_default();
    flags.sort();
    flags.dedup();
    flags
}

/// One audit finding, as it deserializes off the BFF scan/audit response. Wide, plain serde
/// DTO — no transport concern, no rendering concern. Shared by the CSV export, the findings
/// table, and the triage model.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct FindingView {
    #[serde(default)]
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub rule_id: String,
    pub severity: String,
    pub snippet: String,
    pub detail: String,
    /// `active` (enforced), `waived-inline`, or `carried-baseline`.
    #[serde(default = "default_finding_status")]
    pub status: String,
    /// Other rule ids this same location also violates (the server merged them into this
    /// row). Empty for an un-merged finding. Surfaced as a "+N" on the rule and listed in
    /// the detail modal.
    #[serde(default)]
    pub also_matches: Vec<String>,
    /// PREVIEW (CI-security Part B): the server's scan-time deterministic preview pass ran
    /// the rule's underlying tool ITSELF and produced this finding, even though the rule is
    /// NOT yet wired into the repo's gate. Deterministic (stable tool rule-id) but ADVISORY:
    /// "preview — not enforced until wired". Defaults to `false` (back-compatible).
    #[serde(default)]
    pub preview: bool,
    /// For a preview finding, the tool that produced it (`clippy` | `ruff` | `eslint` |
    /// `semgrep`). `None` for non-preview findings. Shown in the Authority badge label.
    #[serde(default)]
    pub preview_tool: Option<String>,
    /// True when this finding is in test/fixture scope.
    #[serde(default)]
    pub in_test: bool,
    /// True when this finding needs manual verification.
    #[serde(default)]
    pub needs_review: bool,
    /// Structured calibration confidence: `"high"` | `"needs-review"`. `None` for findings
    /// calibration never saw (the deterministic floor, preview findings). Mirrors
    /// `camerata_server::onboard::Finding::confidence` on the wire — kept in sync so a field
    /// added server-side is never silently dropped by serde here (see the round-trip
    /// contract tests at the bottom of this module).
    #[serde(default)]
    pub confidence: Option<String>,
    /// Structured remediation-effort estimate: `"low"` | `"medium"` | `"high"`. `None` for
    /// findings calibration never saw. Mirrors `camerata_server::onboard::Finding::effort`.
    #[serde(default)]
    pub effort: Option<String>,
    /// The alternative option this finding was judged AGAINST (audit-integrated alternative
    /// recommendation, docs/design/2026-09-22_audit-integrated-alternatives.md). `None` for a
    /// single-option rule, or for a finding produced before this field existed. Mirrors
    /// `camerata_server::onboard::Finding::evaluated_option_id`. Used by the scan UI to label
    /// each multi-option rule "Evaluated against: <option label>".
    #[serde(default)]
    pub evaluated_option_id: Option<String>,
    /// WHAT THIS ROW IS — the five-kind taxonomy (A5.6), mirrored verbatim from
    /// `camerata_server::onboard::Finding::kind` with the same `#[serde(default, flatten)]`
    /// shape, so the wire's single flat `"kind"` discriminator plus the variant's payload
    /// fields (`deviating_sites`, `convention_label`, `reason`, …) land here as siblings of
    /// this struct's own fields. The UI READS this; it never derives it (the taxonomy's hard
    /// constraint: structured identity, never prose).
    ///
    /// `None` is the `"unspecified"` ALARM state, not a synonym for `Defect`: it means the
    /// producer never assigned a kind, i.e. an unmapped emission path. See
    /// [`kind_surface`] (such a row stays in the Queue, visibly flagged) and
    /// [`is_unspecified_kind`].
    /// Evidence sites ABSORBED into this row when the server merged several findings at
    /// (or around) one location — mirrors `camerata_server::onboard::Finding::also_locations`
    /// verbatim, as [`MergedSiteView`].
    ///
    /// This is C5's field. Pass-1 W7 added it because an absorbed site was reaching NO
    /// artifact: a three-site defect exported as one row naming one file, and the other two
    /// places the bug lives simply vanished. The UI carrying the wire's `kind` but dropping
    /// `also_locations` would re-open that hole on the surface the curator actually reads,
    /// which is the worst place to have it — so it is mirrored with the same round-trip
    /// contract test the other mirrored fields have.
    ///
    /// Empty for an un-merged finding (back-compatible serde default). Note that this is NOT
    /// [`FindingView::also_matches`]: that is the set of other RULE IDS violated at this same
    /// location, while this is the set of other LOCATIONS this one defect touches.
    #[serde(default)]
    pub also_locations: Vec<MergedSiteView>,
    /// The detector's placeholder bindings for this finding (`table` -> `profiles`,
    /// `function-name` -> `send-invite`), mirrored from `camerata_server::onboard::Finding::captures`.
    /// The code viewer's `S` key pre-fills its symbol search from here. Empty for most
    /// AI-judged findings.
    #[serde(default)]
    pub captures: std::collections::BTreeMap<String, String>,
    /// The server's semantic category (`secret-exposure`, `authorization`, ...), mirrored from
    /// `camerata_server::onboard::Finding::category`. `None` for a deterministic finding the
    /// server never classified. Read only through [`FindingView::is_secret_exposure`].
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default, flatten)]
    pub kind: Option<camerata_api_types::audit::FindingKind>,
    /// The stable site key the server assigned this row
    /// ([`camerata_api_types::site_key::site_key`]), mirrored from
    /// `camerata_server::onboard::Finding::site_key`. Empty for a row the server never keyed
    /// (an old report); [`finding_key`] then falls back to the ordinal-0 key.
    #[serde(default)]
    pub site_key: String,
}

#[cfg(test)]
impl FindingView {
    /// Give this fixture row the key the server would give it if its line were the ordinal:
    /// rows that differ only by line stay distinct, as repeats of one snippet do once the server
    /// has numbered them. Call it AFTER setting `line`; a fixture left unkeyed gets the
    /// ordinal-0 key, so two rows that differ only by line would share one.
    pub(crate) fn keyed_by_line(mut self) -> Self {
        self.site_key = camerata_api_types::site_key::site_key(
            &self.repo,
            &self.path,
            &self.rule_id,
            &self.snippet,
            self.line,
        );
        self
    }
}

impl FindingView {
    /// The code this finding shows a reader: never a linter's message
    /// ([`camerata_api_types::snippet::code_shown`]).
    pub fn code_shown(&self) -> &str {
        camerata_api_types::snippet::code_shown(
            &self.snippet,
            self.preview_tool.as_deref(),
            self.captures
                .get(camerata_api_types::snippet::CODE_LINE_CAPTURE)
                .map(String::as_str),
        )
    }

    /// True when this finding is about a leaked credential: the server classed it
    /// `secret-exposure` (the model's rows, and the floor's hardcoded-secret rule), or its rule
    /// id names a secret, a token, a private key or the Supabase service-role key. The rule-id
    /// test is not a fallback: the floor's private-key and vendor-token rows carry NO category
    /// on purpose (on the server a category is a merge key, and two credentials a few lines
    /// apart must stay two rows), so this is the one place they are recognised. The snippet of
    /// such a finding is redacted, so two of them in different repos can look identical while
    /// describing different credentials. Decision memory uses this to keep them apart.
    pub fn is_secret_exposure(&self) -> bool {
        if self.category.as_deref() == Some("secret-exposure") {
            return true;
        }
        let id = self.rule_id.to_ascii_uppercase();
        let words: Vec<&str> = id.split('-').collect();
        let word_starts = |t: &str| words.iter().any(|w| w.starts_with(t));
        word_starts("SECRET")
            || word_starts("HARDCODED")
            || word_starts("CREDENTIAL")
            || word_starts("APIKEY")
            || word_starts("PASSWORD")
            || word_starts("TOKEN")
            || ["API-KEY", "PRIVATE-KEY", "VENDOR-TOKEN", "SUPABASE-KEY"]
                .iter()
                .any(|run| {
                    let run: Vec<&str> = run.split('-').collect();
                    words.windows(run.len()).any(|w| w == run.as_slice())
                })
    }
}

/// One evidence site absorbed into a merged finding — the view-model mirror of
/// `camerata_server::onboard::MergedLocation`, field for field.
///
/// Re-declared here rather than imported because `camerata-ui-core` must not depend on
/// `camerata-server` (the crate is the BFF; the UI is its HTTP client). The shape is pinned
/// against the wire by the round-trip contract tests, which is the same seam
/// `Disposition`/`TriageState` already live on.
#[derive(Clone, PartialEq, Eq, Debug, serde::Deserialize, serde::Serialize)]
pub struct MergedSiteView {
    /// `owner/repo` this site lives in — may differ from the primary's in a multi-repo scan.
    #[serde(default)]
    pub repo: String,
    /// File path within `repo`.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// The rule id this site was originally flagged under, before it was absorbed.
    pub rule_id: String,
    /// The offending line this site cited.
    #[serde(default)]
    pub snippet: String,
    /// True when this site is a pure CONSEQUENCE of the primary's root cause rather than an
    /// additional place that needs the same fix. The detail pane subordinates these under an
    /// "also affects" sub-label, which is exactly what the server field's doc says it means.
    #[serde(default)]
    pub consequence: bool,
}

/// How many places this one finding touches: its own site, plus every absorbed one.
///
/// Computed rather than read off a wire field, per design §10: "the UI can compute
/// `1 + also_locations.len()` identically, which is the better choice — one source of truth,
/// no new wire field." Never zero: a finding always has its own site.
pub fn site_count(f: &FindingView) -> usize {
    1 + f.also_locations.len()
}
