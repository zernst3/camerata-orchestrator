//! W11: the `kind` reclassification that resolved the `default_with_exceptions`/`default = false`
//! contradiction, held against the taxonomy's OWN stated rules.
//!
//! These live in an integration test (rather than `crates/rules/src/lib.rs`'s `mod tests`)
//! deliberately: `lib.rs` carries a concurrent workstream's in-flight W12 security-rule test, and
//! this file is wholly owned by W11 so neither sweeps up the other's uncommitted work.
//!
//! The authority under test is the `RuleKind` doc comment in `crates/rules/src/lib.rs` (~line 147):
//!
//! > `RuleKind::Decision` — the alternatives genuinely hold EQUAL weight (e.g. API versioning
//! > scheme, ID representation, package-by-feature vs. package-by-layer). The only reportable
//! > condition is INCONSISTENCY across the codebase, never "the repo picked option B" by itself.
//! > **No option on a `decision`-kind rule should carry `violates = true`.**
//!
//! and, for `DefaultWithExceptions`, that "one option is correct UNLESS justified" — which only
//! means anything if the rule actually resolves a default AND names at least one deviation.

use camerata_rules::{load_corpus, RuleKind, RuleSet, DEFAULT_CORPUS_PATH};

/// Load the real shipped corpus, or `None` when it is not checked out — mirrors the
/// `path.exists()` skip guard the in-crate `req_a5_1` corpus tests use, so this file behaves
/// identically in a corpus-less checkout rather than failing spuriously.
async fn corpus() -> Option<RuleSet> {
    let path = std::path::Path::new(DEFAULT_CORPUS_PATH);
    if !path.exists() {
        return None;
    }
    Some(load_corpus(path).await.expect("corpus loads"))
}

/// W11, the taxonomy's own words: "No option on a `decision`-kind rule should carry
/// `violates = true`." Asserted over the whole corpus: a `decision` rule with a
/// flagged option is a contradiction wherever it appears.
///
/// TEST DISCIPLINE exception (a), W17: a fourth kind
/// (`RuleKind::DecisionWithFloor`) was added, so the invariant is restated as an EXHAUSTIVE
/// `match` over `Option<RuleKind>` instead of an `== Some(Decision)` comparison. Nothing the
/// test asserted was weakened — `decision` still permits no flag, and the three other kinds
/// still do. What changed is that the fourth kind had to state its answer to be compiled at all,
/// rather than inheriting one by falling past a comparison it does not match. A new variant
/// silently matching a catch-all is how this corpus accumulated inert mechanisms, so the match
/// has no `_` arm and a FIFTH kind will not compile until someone decides.
#[tokio::test]
async fn no_decision_kind_rule_in_the_corpus_carries_a_violates_flag() {
    let Some(set) = corpus().await else {
        return;
    };

    /// Whether a rule of this kind may carry a `violates` option. Mirrors
    /// `RuleKind::permits_violates_flag` DELIBERATELY rather than calling it: this test is the
    /// independent statement of the taxonomy's rule, and asserting it by calling the production
    /// predicate would only prove the predicate equals itself. The equality of the two is
    /// asserted separately, in `w17_decision_with_floor_kind.rs`.
    fn flags_permitted(kind: Option<RuleKind>) -> bool {
        match kind {
            // No acceptable alternative anywhere; the flag records which option is the fault.
            Some(RuleKind::Defect) => true,
            // The premise is that the alternatives hold EQUAL weight. A flag contradicts it.
            Some(RuleKind::Decision) => false,
            // The "exceptions" half of the name IS the degenerate options.
            Some(RuleKind::DefaultWithExceptions) => true,
            // W17: equal-weight options PLUS named faults. The faults are the whole point.
            Some(RuleKind::DecisionWithFloor) => true,
            // `rules_missing_kind` fails the build on this separately; it is not this sweep's
            // business, and treating it as flag-permitting keeps the two gates from overlapping.
            None => true,
        }
    }

    let offenders: Vec<String> = set
        .iter()
        .filter(|r| !flags_permitted(r.kind))
        .filter_map(|r| {
            let flagged: Vec<&str> = r
                .options
                .iter()
                .filter(|o| o.violates)
                .map(|o| o.id.as_str())
                .collect();
            (!flagged.is_empty()).then(|| format!("{} (kind {:?}): {:?}", r.id.0, r.kind, flagged))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "a `decision`-kind rule must carry no `violates` option (RuleKind docs, lib.rs): {offenders:#?}"
    );

    // Guard the sweep against silently passing because the corpus has no decision rules at all.
    let swept = set.iter().filter(|r| !flags_permitted(r.kind)).count();
    assert!(
        swept >= 7,
        "sweep is vacuous: only {swept} rules of a flag-forbidding kind loaded"
    );

    // And the complement, so the sweep is proven to be a PARTITION rather than a filter that
    // happens to select nothing interesting: the flag-permitting kinds must actually be using
    // the flag somewhere, or `flags_permitted` could return true for everything undetected.
    let flagged_elsewhere = set
        .iter()
        .filter(|r| flags_permitted(r.kind))
        .filter(|r| r.options.iter().any(|o| o.violates))
        .count();
    assert!(
        flagged_elsewhere >= 50,
        "only {flagged_elsewhere} flag-PERMITTING rules actually carry a flag; if this collapses, \
         `flags_permitted` is no longer dividing the corpus and the sweep above proves nothing"
    );
}
