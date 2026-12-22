use super::*;

// rules_csv, RuleOptionView, RuleSourceView, ProposedRuleView, default_draft moved to
// camerata-ui-core::rules (re-exported below).

/// Map a verification string to `(badge_label, css_modifier)`.
///
/// Used in every table that shows rules (proposed-rules in onboarding, corpus
/// in the Rules window, applied in the Rules window) and in the rule detail
/// modal. Pure function so it is unit-testable without a DOM.
///
/// CSS modifiers correspond to `.verif-badge.<modifier>` rules in GLOBAL_CSS:
/// - `verified`     -> green checkmark badge ("Verified")
/// - `grounded`     -> blue source-dot badge ("\u{29bf} Grounded")
/// - `draft`        -> muted italic badge ("Draft")
/// - `needs_recheck`-> amber warning badge ("Needs re-check")
/// - anything else  -> same as `draft`
// verif_badge + all rules view-model items now live in the framework-agnostic core
// (RUST-HEADLESS-CORE-1); re-exported here so all call sites are unchanged.
pub(super) use camerata_ui_core::rules::{
    bucket_of, project_level_insert, rules_csv, rules_needing_option_chosen, split_needs_review,
    verif_badge, ProposedRuleView, RuleOptionView, RuleSourceView, SelectionBucket,
};

mod applied_rules;
mod apply_api;
mod custom_rules;
mod detail_and_custom;
mod detail_modal;
mod drift;
mod editors_models;
mod editors_policy;
mod emit_control;
mod proposed_table;
mod rules_view;
mod ruleset_json;

pub use applied_rules::*;
pub(in crate::cockpit) use apply_api::*;
// The detected stack row is also drawn by the review gallery (`gallery/stack_states.rs`).
pub(crate) use apply_api::StackView;
pub use custom_rules::*;
pub use detail_and_custom::*;
pub use detail_modal::*;
pub use drift::*;
pub use editors_models::*;
pub use editors_policy::*;
pub use emit_control::*;
pub use proposed_table::*;
pub use rules_view::*;
pub use ruleset_json::*;

#[cfg(test)]
#[path = "rules/tests/unit.rs"]
mod tests;

// ── Tier-2: network-helper tests (wiremock) ───────────────────────────────────
// Each test points a `reqwest` helper at a fake BFF via the CAMERATA_BFF_URL seam and
// asserts the request it issues (method + path + exact body for mutating calls) and how
// it parses the response. Every test carries BOTH attributes in this order:
//   #[tokio::test]            (outer)
//   #[serial_test::serial(process_env)]   (inner — serializes env-mutating tests crate-wide)
// CAMERATA_BFF_URL is a process-global; without the serial key these race under cargo's
// parallel test threads and go flaky. Mirrors crates/ui/src/chat.rs precisely.
#[cfg(test)]
#[path = "rules/tests/bff.rs"]
mod bff_tests;

// The Open governance PR control on a client engagement, clicked for real (#785).
#[cfg(test)]
#[path = "rules/tests/delivery_click.rs"]
mod delivery_click_tests;

// A rule ticked while the saved review is still being read stays ticked.
#[cfg(test)]
#[path = "rules/tests/late_restore.rs"]
mod late_restore_tests;

// ── Tier-1: component render tests (dioxus-ssr) ────────────────────────────────
// Render a component headlessly (VirtualDom + dioxus_ssr) and assert its static STRUCTURE
// via stable class names / labels. No interaction, no async-loaded data (use_resource is
// pending on first render). Components that read use_context must have it provided in the
// harness. SSR HTML-escapes &/</>, so we assert class names + unescaped leading words.
#[cfg(test)]
#[path = "rules/tests/render.rs"]
mod render_tests;
