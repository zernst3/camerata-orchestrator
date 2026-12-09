//! The alternatives controls, the why-modal and the re-run bar. The rule options source that
//! draws them lives in `rule_options.rs`.

use super::*;

/// Feature B — the compliance-safety gate (backend-safety-and-live-models design doc):
/// BACK-COMPAT FALLBACK ONLY. The server now sets an explicit `ScanReport.blocked` flag on a
/// `Blocked` resolution (API-only project, no Anthropic key), which the caller keys off
/// directly. This shape-inference remains solely for reports serialized before that flag
/// existed. It detects the zero-stats-plus-message shape a block leaves behind — but excludes
/// any `⚠ COMPLIANCE:`-prefixed message, since that marks a `CliFallbackWarn` scan (which DID
/// run, just on the CLI) and could otherwise be mistaken for a block when it happened to scan
/// an empty repo.
pub(super) fn scan_report_looks_blocked(report: &ScanReportView) -> bool {
    !report.gated
        && report.files_scanned == 0
        && report.findings.is_empty()
        && report.proposed_rules.is_empty()
        && report
            .message
            .as_deref()
            .is_some_and(|m| !m.trim().is_empty() && !m.contains(COMPLIANCE_NOTE_PREFIX))
}

/// The exact prefix `audit_repos` (crates/server/src/onboard.rs) attaches to a
/// `CliFallbackWarn` resolution's message before folding it into the report's joined-by-
/// " · " `notes` -> `message`. Kept as a single constant so the UI-side split below and any
/// future match stay byte-for-byte in sync with the server string.
pub(super) const COMPLIANCE_NOTE_PREFIX: &str = "\u{26a0} COMPLIANCE:";

/// Split a `ScanReport::message` into `(compliance-warning notes, remaining notes)`.
///
/// `audit_repos` joins every note for the run with `" · "` into one string (see
/// crates/server/src/onboard.rs ~line 600), so a `⚠ COMPLIANCE:`-prefixed `CliFallbackWarn`
/// warning can arrive interleaved with ordinary per-repo scan notes ("AI review deselected",
/// "audit failed", etc). This pulls the compliance-prefixed segments out (prefix stripped,
/// trimmed) so the caller can render them in a dedicated, higher-alarm banner instead of
/// letting them blend into the routine note line. Returns `other` as `None` when nothing is
/// left over, so the caller can skip rendering an empty `.scan-note` box.
pub(super) fn split_compliance_notes(message: &str) -> (Vec<String>, Option<String>) {
    let mut compliance = Vec::new();
    let mut other = Vec::new();
    for part in message.split(" · ") {
        let trimmed = part.trim();
        match trimmed.strip_prefix(COMPLIANCE_NOTE_PREFIX) {
            Some(rest) => compliance.push(rest.trim().to_string()),
            None => {
                if !trimmed.is_empty() {
                    other.push(trimmed.to_string());
                }
            }
        }
    }
    let other = if other.is_empty() {
        None
    } else {
        Some(other.join(" · "))
    };
    (compliance, other)
}

/// Re-run button / sticky-bar label: singular "rule" for exactly one staged override, plural
/// otherwise. It says "inspection", not "scan" (#800). Pure so the pluralization is unit-tested without a render.
pub(in crate::cockpit) fn rescan_button_label(pending: usize) -> String {
    if pending == 1 {
        "Re-run inspection for 1 changed rule".to_string()
    } else {
        format!("Re-run inspection for {pending} changed rules")
    }
}

/// Pure staging decision for the "Change" dropdown: picking the option a rule is ALREADY
/// evaluated against clears any staged override for it (back to the AI's pick, or whatever a
/// prior rescan applied); picking anything else stages that rule's override. Extracted out of
/// the `<select>`'s `onchange` handler so this decision has a directly-testable pure core — a
/// Tier-1 SSR render test cannot simulate a real `<select>` change event (see docs/UI_TESTING.md).
pub(in crate::cockpit) fn stage_or_clear_override(
    pending: &mut std::collections::HashMap<String, String>,
    rule_id: &str,
    evaluated_option_id: &str,
    picked_option_id: &str,
) {
    if picked_option_id == evaluated_option_id {
        pending.remove(rule_id);
    } else {
        pending.insert(rule_id.to_string(), picked_option_id.to_string());
    }
}

/// ONE multi-option rule's ALTERNATIVES CONTROL LINE, flattened into exactly what renders.
///
/// Flat, owned, `PartialEq` data rather than the three sources it is joined from
/// (`ProposedRuleView`, `RuleRecommendationView`, the staged-override map) — the same shape,
/// and the same reason, as `DetailPaneRow`. Every judgement (which
/// option the rule is CURRENTLY evaluated against, which badge that earns, whether the
/// override is staged) is made once in [`alternative_controls_row`] and unit-tested there;
/// the component chooses words and pixels.
///
/// Built as a precondition of design §9.1, which moves this line off the standalone panel and
/// into the surfaces that describe the rule. A line that can only be produced inside one
/// component's render body cannot move anywhere.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct AlternativeControlsRow {
    pub rule_id: String,
    pub title: String,
    /// How many of this scan's findings are attributed to this rule. Zero is a normal and
    /// important value: a multi-option rule the codebase fully complies with still needs
    /// reviewing, because the review is of the OPTION, not of the violations.
    pub finding_count: usize,
    /// The option the rule is evaluated against RIGHT NOW, resolved in priority order:
    /// a staged override, else the option the findings were actually produced under, else
    /// the AI's recommendation, else the rule's declared default.
    pub evaluated_option_id: String,
    /// That option's authored label, or `(none)` when the id matches no option on the rule.
    pub evaluated_label: String,
    pub badge_class: &'static str,
    pub badge_text: &'static str,
    /// An override is staged for this rule and has not been rescanned yet.
    pub staged: bool,
    /// The architect has explicitly accepted this rule's current pick in this session.
    pub accepted: bool,
    /// The model judged the rule applicable to this repo. `false` renders a warning.
    pub applicable: bool,
    /// The `file:line` citation the model grounded its pick in, when it gave one.
    pub evidence: Option<String>,
    /// `(option_id, label)` for the Change select, in the rule's own order.
    pub options: Vec<(String, String)>,
    /// The model's reasoning, for the Why? modal.
    pub reasoning: String,
    /// The model's raw answer was not a real option and the pick shown is a fallback.
    pub hallucinated: bool,
}

/// The badge for a rule that has a convention record (convention model design, section 8): where
/// the standard came from, in words. "AI recommended" is never one of them.
pub(in crate::cockpit) fn convention_badge(
    c: &camerata_api_types::audit::RuleConvention,
) -> (&'static str, &'static str) {
    use camerata_api_types::audit::StandardSource;
    if c.standard.left_to_client {
        return ("rec-badge", "Left to the client");
    }
    match (&c.standard.option_id, c.standard.source) {
        (Some(_), StandardSource::Reviewer) => ("rec-badge rec-badge-yours", "Set by you"),
        (Some(_), StandardSource::RuleDefault) => ("rec-badge", "The rule's default"),
        (Some(_), StandardSource::EarlierChoice) => ("rec-badge", "Your project's earlier choice"),
        (Some(_), StandardSource::MostCommon) => ("rec-badge", "The option most places follow"),
        (Some(_), _) => ("rec-badge", "Observed in the code"),
        (None, _) => ("rec-badge rec-badge-pending", "Proposal, no convention yet"),
    }
}

/// The convention record a rule's row rules on. The row shows the by-rule recommendation, which
/// is the one of the repo scanned last (`ScanReport::recommendations`), so with several repos the
/// record is that repo's, never the first repo's by accident: a pick rules on the (repo, rule) the
/// row is about.
pub(in crate::cockpit) fn record_for_rule<'a>(
    conventions: &'a [camerata_api_types::audit::RuleConvention],
    repos: &[String],
    rule_id: &str,
    recommendation_repo: &str,
) -> Option<&'a camerata_api_types::audit::RuleConvention> {
    let of_rule = conventions
        .iter()
        .filter(|c| c.rule_id.eq_ignore_ascii_case(rule_id));
    if recommendation_repo.is_empty() {
        // A report from before the recommendation carried its repo: the repo scanned last.
        return of_rule.max_by_key(|c| repos.iter().position(|r| r == &c.repo));
    }
    // The row shows this repo's recommendation, so it rules on this repo's record.
    of_rule.rev().find(|c| c.repo == recommendation_repo)
}

/// Build one rule's control line out of the scan's three sources. PURE, so the priority order
/// below is unit-testable rather than buried in a render body.
///
/// `evaluated_by_rule` maps rule id -> the option id that rule's findings were produced under
/// (every finding for one rule shares it); `staged` is the pending override, if any.
pub(in crate::cockpit) fn alternative_controls_row(
    rule: &ProposedRuleView,
    rec: &RuleRecommendationView,
    finding_count: usize,
    evaluated_in_findings: Option<&str>,
    staged: Option<&str>,
    accepted: bool,
) -> AlternativeControlsRow {
    // THE PRIORITY ORDER, and why it is this way round. A staged override wins because it is
    // what the next rescan will use and the curator needs to see what he just picked. Below
    // that, the option the FINDINGS were produced under beats the AI's recommendation,
    // because a prior rescan can have already applied an override that the recommendation
    // field does not know about — showing the recommendation there would describe the scan
    // the curator is NOT looking at.
    let evaluated_option_id = staged
        .map(str::to_string)
        .or_else(|| evaluated_in_findings.map(str::to_string))
        .or_else(|| Some(rec.recommended_option_id.clone()).filter(|s| !s.is_empty()))
        .or_else(|| rule.default_option.clone())
        .unwrap_or_default();
    let evaluated_label = rule
        .options
        .iter()
        .find(|o| o.id == evaluated_option_id)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| "(none)".to_string());
    let (badge_class, badge_text) = if staged.is_some() {
        ("rec-badge rec-badge-pending", "Override, pending re-run")
    } else if rec.operator_chosen {
        ("rec-badge rec-badge-yours", "Your choice")
    } else {
        ("rec-badge rec-badge-ai", "AI recommended")
    };
    AlternativeControlsRow {
        rule_id: rule.id.clone(),
        title: rule.title.clone(),
        finding_count,
        evaluated_option_id,
        evaluated_label,
        badge_class,
        badge_text,
        staged: staged.is_some(),
        accepted,
        applicable: rec.applicable,
        evidence: rec.evidence.clone().filter(|e| !e.is_empty()),
        options: rule
            .options
            .iter()
            .map(|o| (o.id.clone(), o.label.clone()))
            .collect(),
        reasoning: rec.recommendation_reasoning.clone(),
        hallucinated: rec.hallucinated,
    }
}

/// THE ALTERNATIVES CONTROL LINE, rendered (design §4's group-header line, §9.1's relocation).
///
/// > Evaluated against: URI-versioned endpoints (AI recommended) · Why? · Change
///
/// Props-only, so SSR can render it in every badge state — including the two a click would be
/// needed to reach through the panel (an override staged, and an accepted rule). That is the
/// same discipline `ProcessGate`, `QueueRuleHeader` and `FindingDetailPane` are built on, and
/// it is what makes §9.1's relocation checkable rather than hopeful: the line can now be
/// rendered anywhere a rule id is, and asserted on wherever it lands.
#[component]
pub(in crate::cockpit) fn RuleAlternativeControls(
    row: AlternativeControlsRow,
    /// Open the Why? modal for this rule.
    on_why: Callback<()>,
    /// The curator picked an option in the Change select. Invoked with the picked option id;
    /// the caller decides whether that stages an override or clears one
    /// (see [`stage_or_clear_override`]).
    on_pick: Callback<String>,
) -> Element {
    let evaluated_id = row.evaluated_option_id.clone();
    rsx! {
        div { class: "rec-row", key: "{row.rule_id}",
            div { class: "rec-row-main",
                span { class: "rec-row-id", "{row.rule_id}" }
                span { class: "rec-row-title", "{row.title}" }
                span { class: "rec-row-count",
                    if row.finding_count == 0 { "0 findings" } else { "{row.finding_count} finding(s)" }
                }
            }
            div { class: "rec-line",
                "Evaluated against: "
                strong { "{row.evaluated_label}" }
                span { class: "{row.badge_class}", "{row.badge_text}" }
                if row.accepted {
                    span { class: "rec-badge rec-badge-accepted", "Accepted" }
                }
                if !row.applicable {
                    span { class: "rec-not-applicable", "Not applicable to this repo" }
                }
                button {
                    class: "btn-edit-sm rec-why",
                    onclick: move |_| on_why.call(()),
                    "Why?"
                }
            }
            // Evidence (P7): the file:line citation the model grounded its pick in — "a wrong
            // pick costs a glance, not a false finding". Absent for legacy reports and
            // operator-forced picks with no model evidence, so this line only renders when
            // present.
            if let Some(ev) = row.evidence.clone() {
                span { class: "rec-evidence", "Evidence: {ev}" }
            }
            select {
                id: "{super::rule_options::header_control_id(\"change\", &super::rule_options::rule_slug(&row.rule_id))}",
                class: "rec-select",
                "data-rule": "{row.rule_id}",
                value: "{evaluated_id}",
                onchange: move |e: Event<FormData>| on_pick.call(e.value()),
                for (id , label) in row.options.iter() {
                    option { key: "{id}", value: "{id}", "{label}" }
                }
            }
        }
    }
}

/// The "Why?" explanation modal: shows the recommendation's reasoning (or a fallback note if
/// none was recorded) plus a hallucination notice when the model's raw answer had to be
/// corrected. Extracted out of the rule options host as its own props-only component so it
/// can be render-tested directly in its "open" shape — the parent only mounts it conditionally
/// on a local `use_signal`, which a Tier-1 SSR test cannot toggle via a simulated click.
#[component]
pub(in crate::cockpit) fn RuleWhyModal(
    rule_id: String,
    title: String,
    reasoning: String,
    hallucinated: bool,
    on_close: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "rule-modal-overlay", onclick: move |_| on_close.call(()),
            div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "{rule_id}" }
                    button { class: "rule-modal-close", onclick: move |_| on_close.call(()), "\u{2715}" }
                }
                p { class: "rule-modal-title", "{title}" }
                p { class: "rule-modal-label", "Why this alternative" }
                p { class: "rec-modal-reasoning",
                    if reasoning.is_empty() {
                        "No reasoning was recorded for this recommendation."
                    } else {
                        "{reasoning}"
                    }
                }
                if hallucinated {
                    span { class: "rec-hallucinated-note",
                        "The model did not return a valid choice for this rule; this is the selected or default option shown instead."
                    }
                }
            }
        }
    }
}

/// The sticky batched-rescan action bar: appears once at least one override is staged, showing
/// the count and a button that fires the batched rescan. Extracted out of
/// the rule options host as its own props-driven component so the "N staged overrides shows
/// the bar with the right count" shape is render-testable directly (a Tier-1 SSR test cannot
/// stage an override via a simulated `<select>` change to reach this state through the parent).
#[component]
pub(in crate::cockpit) fn RescanStickyBar(
    pending_count: usize,
    rescanning: bool,
    on_rescan: EventHandler<()>,
) -> Element {
    // A rescan re-reads the source, so it is off while any of the project's source is deleted
    // (the hint carries the way back).
    let block = crate::source_ui::use_scan_block();
    rsx! {
        div { class: "rec-sticky-bar",
            span { class: "rec-sticky-label", "{rescan_button_label(pending_count)}" }
            button {
                class: "btn-run",
                disabled: rescanning || block.is_some(),
                onclick: move |_| on_rescan.call(()),
                if rescanning { "Re-running\u{2026}" } else { "{rescan_button_label(pending_count)}" }
            }
            if let Some(block) = block.clone() {
                crate::source_ui::ScanBlockNotice { block }
            }
        }
    }
}
