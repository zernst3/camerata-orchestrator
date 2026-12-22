//! The deterministic architectural-rule executor seam.
//!
//! See `docs/design/2026-07-26_architectural-executor-feasibility.md` §2 for the design
//! rationale. This module generalizes the unit of analysis from "parsed module" (the
//! 06-19 ADR's rejected shape) to "repo view": a checker builds whatever private model it
//! needs (an AST, a migration timeline, an import graph) from a slice of `(path, content)`
//! pairs and answers a fixed set of rule ids deterministically. No LLM, no network, no
//! process spawn — a checker is a pure function over text that already lives in memory
//! (the scan's file walk already produced it).
//!
//! # What lives here vs. what lives in `crates/server`
//!
//! The trait, the shared violation type, glob-interest matching, and the checker registry
//! live in THIS crate (`camerata-checks`) because they have no dependency on the server's
//! `Finding` wire type. The adapter that turns an [`ArchViolation`] into a `Finding` lives
//! in `crates/server` (`onboard::architectural`) instead — `camerata-checks` does not (and
//! must not) depend on `camerata-server`, so the adapter has to live on the consuming side
//! of that boundary. This mirrors how `manifest_runner.rs` and `vcs_action.rs` already
//! split "the deterministic engine" from "how the caller renders its output."

/// The shared input currency every `ArchChecker` sees: the repo's spec (`owner/repo` or a
/// local path label) plus every `(path, content)` pair the caller already has in memory.
/// Callers construct this from what they already hold — the scan from its in-memory file
/// walk (`onboard::audit_repos`), a future Layer-2 runner from a worktree read.
pub struct RepoView<'a> {
    /// `owner/repo` (or a local-dir label) — carried through to violations for logging /
    /// multi-repo callers, even though a checker itself never branches on it.
    pub spec: &'a str,
    /// Every file the checker MAY read, as `(path, content)` pairs. A checker should only
    /// look at files whose path matches one of its own [`ArchChecker::interest_globs`] —
    /// the caller is not required to pre-filter, but pre-filtering keeps the checker cheap.
    pub files: &'a [(String, String)],
    /// How long a checker may spend highlighting one file to read its code tokens (#1023): the
    /// batch inspection's Batch highlight budget per file, or the write-time gate's. A file
    /// past it is a Not assessed row naming the budget, never read as clean.
    pub highlight_budget: crate::extract::highlight_budget::HighlightBudget,
}

/// The severity vocabulary a violation carries — matches the existing `Finding.severity`
/// string vocabulary (`crates/server/src/onboard.rs`) so the adapter is a direct copy, not
/// a re-mapping. `low` is reserved for down-ranking elsewhere (test-scope); a checker never
/// emits it directly.
pub const SEVERITY_CRITICAL: &str = "critical";
pub const SEVERITY_HIGH: &str = "high";
pub const SEVERITY_MEDIUM: &str = "medium";
/// Informational: a true observation that is NOT a live defect — a suggestion honestly
/// bucketed out of the actionable matrix (do_now/do_next/plan) but still surfaced in the
/// report so it is never hidden (the over-tell rule). A checker emits this for a
/// reachability-gated observation whose threat model does not currently apply (e.g. a
/// no-RLS table in a schema PostgREST does not serve — see `rls_checker`).
pub const SEVERITY_INFO: &str = "info";

/// How a violation is to be read. A deterministic fact is not always a defect: "anyone can read
/// this collection" is a true statement about a rules file with a legitimate reading (public
/// content), and "this rules file could not be parsed" is not a statement about the code at all.
/// The grade lets a checker state the fact and have the pipeline hold it for review, or report
/// that it did not assess, instead of asserting a defect it cannot prove.
///
/// Every checker that existed before the grade was added emits [`ViolationGrade::Defect`], so its
/// behaviour is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViolationGrade {
    /// An objective fault, asserted as a defect (the only grade a checker had before this seam).
    Defect,
    /// A true fact with a legitimate reading, held for review rather than asserted: the report
    /// routes it to the held bucket exactly as a calibration-doubt row, and the write-time gate
    /// never bounces an agent on it.
    Review,
    /// The checker could not assess this input (an unreadable rules file, rules that live only in
    /// the console). Reported as "not assessed"; never a defect, never a clean credit, never a
    /// bounce.
    NotAssessed,
}

impl ViolationGrade {
    /// Whether this grade counts toward a rule's emitted-finding total (a defect or a held
    /// review row; a not-assessed row is neither a finding nor a clean result).
    pub fn counts_as_finding(self) -> bool {
        !matches!(self, ViolationGrade::NotAssessed)
    }

    /// Stable lowercase tag for machine output.
    pub fn as_str(self) -> &'static str {
        match self {
            ViolationGrade::Defect => "defect",
            ViolationGrade::Review => "review",
            ViolationGrade::NotAssessed => "not_assessed",
        }
    }
}

/// One violation found by a deterministic architectural checker. Carries enough to build a
/// `Finding` on the server side without the adapter having to re-derive anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchViolation {
    /// How this violation is read: an asserted defect, a fact held for review, or a
    /// not-assessed notice. Every pre-existing checker emits [`ViolationGrade::Defect`].
    pub grade: ViolationGrade,
    /// The rule id this violation answers (e.g. `SUPABASE-RLS-ENABLED-1`). Must be one of
    /// the emitting checker's own [`ArchChecker::rule_ids`].
    pub rule_id: String,
    /// The file (repo-relative path) the violation is attributed to — for a migration-replay
    /// finding, the file that LAST established the flagged end-state (not necessarily the
    /// file that first created the object).
    pub file: String,
    /// The 1-based line, within `file`, of the establishing statement. `0` when no single
    /// line is meaningful (e.g. a config-level finding).
    pub line: usize,
    /// The table, view, function, or other object name the finding is about, when the
    /// checker's model names one. `None` for object-less findings.
    pub object: Option<String>,
    /// Human-readable explanation — carries the buyer-facing framing AND (for the Supabase
    /// checkers) the honesty caveat from the design spec §4. This is what the adapter copies
    /// into `Finding.detail` verbatim.
    pub message: String,
    /// `critical` | `high` | `medium` — see the `SEVERITY_*` constants above.
    pub severity: &'static str,
}

/// A deterministic architectural checker: builds a per-repo model and answers a fixed set
/// of corpus rule ids over it. See the module doc for the shape rationale.
pub trait ArchChecker: Send + Sync {
    /// Corpus rule ids this checker can answer (e.g. `SUPABASE-RLS-ENABLED-1`). A checker
    /// only RUNS when the caller's selected ruleset intersects this set.
    fn rule_ids(&self) -> &'static [&'static str];

    /// Path globs the checker needs to see (e.g. `supabase/migrations/*.sql`). Lets a
    /// caller decide "does this checker even apply" without running it: zero matching files
    /// means skip, never a false "✓ clean" — see [`checker_applies`].
    fn interest_globs(&self) -> &'static [&'static str];

    /// Repo-relative paths this checker needs beyond its static [`Self::interest_globs`],
    /// decided from the files the globs already collected (a rules file the project config
    /// names under any name). A worktree loader reads them after the glob walk, so a checker can
    /// keep its globs narrow without going blind to a renamed file. The default asks for none.
    fn extra_interest_paths(&self, files: &[(String, String)]) -> Vec<String> {
        let _ = files;
        Vec::new()
    }

    /// Build the model from the supplied files and answer every rule this checker owns.
    /// Must never panic — a malformed / adversarial input file should degrade to fewer (or
    /// zero) violations, never a crash that takes the whole scan down with it.
    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation>;

    /// Whether this checker's rule ids should STAY in the LLM-advisory prompt rather than be
    /// subtracted from it by [`all_checker_rule_ids`] (see design doc D3,
    /// `docs/design/2026-07-27_ast-extractor-layer.md` §0). Fully-deterministic checkers
    /// (the default, `false`) answer their rule ids exactly, so fuzzing the same rule with an
    /// LLM would be strictly worse — those ids ARE subtracted. A checker whose verdict is
    /// UNCONDITIONALLY advisory by the rule's OWN design — not because config is missing (see
    /// [`Self::config_unsatisfied_for`] for that per-repo case), but because the corpus rule
    /// itself draws a hard line between a greppable facet and a review-verified one (today:
    /// `ResourceLifecycleChecker`'s spawn facet — `ARCH-RESOURCE-LIFECYCLE-1`'s own TOML stops
    /// at "spawn disposition is mechanically checkable," leaving "tracked shutdown" and
    /// "temp-file RAII" to review) — returns `true`: its findings are `needs-review` grade, so
    /// the rule stays eligible for an independent AI read even though a native checker also
    /// runs over it. Kept as a trait method (not a second registry or a config flag) to keep
    /// the seam a single flat list, per the design memo's "no shared enriched model,
    /// checker-owned models" philosophy carried over to this smaller decision.
    fn advisory_coexisting(&self) -> bool {
        false
    }

    /// Whether a `Defect`-graded finding of this checker is to be read as needs-review by a CI
    /// consumer (`camerata-check`). The default follows [`Self::advisory_coexisting`]: a checker
    /// whose findings are advisory by the rule's own design is needs-review in CI. A checker can
    /// keep its rule ids in the advisory prompt (for the judgment half of a rule) while its
    /// `Defect` findings are still deterministic facts CI must fail on: it returns `false` here.
    fn defects_need_review(&self) -> bool {
        self.advisory_coexisting()
    }

    /// Whether the Layer-2 write-time gate ([`crate::arch_check_runner::NativeArchCheckRunner`])
    /// may run this checker against an agent's worktree. The default is `true`. A checker that
    /// returns `false` is a SCAN and CI rule only: a violation there would bounce work that is
    /// legitimately unfinished or that ends in scaffolding, and a bounce teaches an agent to
    /// silence the rule rather than satisfy it. The scan ([`all_checkers`] via the server's
    /// architectural tier) and the standalone CI binary ignore this flag.
    fn runs_at_write_time(&self) -> bool {
        true
    }

    /// D3 (config-aware degradation, `docs/design/2026-07-27_ast-extractor-layer.md` §0):
    /// whether THIS checker needs `.camerata/architecture.toml` config it does NOT find in
    /// `repo` to answer its rule ids deterministically. Returns `true` only for a
    /// config-gated checker (an import-boundary / layering checker, Pass 4b-2+) whose repo
    /// lacks the config section it needs — in that case its rule ids must STAY in the
    /// LLM-advisory prompt for THIS repo, exactly as if the checker weren't registered at
    /// all (see [`checker_rule_ids_for_repo`]).
    ///
    /// The default (`false`) covers every checker registered as of this pass: none of them
    /// are config-gated yet (Group A + the two Supabase migration-replay checkers all answer
    /// their rules from the repo's files alone, no config needed), so the per-repo exclusion
    /// set is IDENTICAL to the static [`all_checker_rule_ids`] set until the first
    /// config-gated checker (`ImportBoundaryChecker`, Pass 4b-2) lands.
    ///
    /// Kept as a per-repo trait method (not a global flag) because config presence is a
    /// PER-REPO fact — a config-gated checker might be fully deterministic for one repo in a
    /// multi-repo scan and advisory-only for another, in the SAME run.
    fn config_unsatisfied_for(&self, repo: &RepoView<'_>) -> bool {
        let _ = repo;
        false
    }
}

/// Whether `checker` has at least one file of interest in `files` — the "zero matching
/// files ⇒ skip, never a false clean" rule from the design memo. Callers MUST gate
/// `ArchChecker::check` on this (or the equivalent per-checker filtering) so a repo with no
/// `supabase/` directory never gets a spurious "no RLS findings" read as "RLS is fine."
pub fn checker_applies(checker: &dyn ArchChecker, files: &[(String, String)]) -> bool {
    any_file_matches_globs(checker.interest_globs(), files)
}

/// Whether any `(path, _)` in `files` matches at least one of `globs`.
pub fn any_file_matches_globs(globs: &[&str], files: &[(String, String)]) -> bool {
    files.iter().any(|(path, _)| matches_any_glob(globs, path))
}

/// Whether `path` matches at least one of `globs`.
pub fn matches_any_glob(globs: &[&str], path: &str) -> bool {
    globs.iter().any(|g| glob_match(g, path))
}

/// A minimal glob matcher: `*` matches any run of characters WITHIN a path segment (never
/// crossing a `/`); a bare `**` SEGMENT matches zero or more whole path segments (see the
/// Pass 4a seam-amendment note in `docs/design/2026-07-27_ast-extractor-layer.md` §1/§4);
/// every other character (including `/`) must match literally. This is intentionally not a
/// general glob engine (no `?`, no character classes) — every glob this seam ships is a
/// fixed, simple pattern, and a minimal matcher is easier to reason about and to keep
/// panic-free than pulling in a crate.
pub fn glob_match(glob: &str, path: &str) -> bool {
    // Normalize a leading "./" some callers may carry (defensive; today's callers don't).
    let path = path.strip_prefix("./").unwrap_or(path);
    let glob_segs: Vec<&str> = glob.split('/').collect();
    let path_segs: Vec<&str> = path.split('/').collect();
    glob_match_segments(&glob_segs, &path_segs)
}

/// Recursive segment-by-segment match, the engine behind [`glob_match`]. A `**` glob
/// segment matches zero-or-more path segments (tried both ways via backtracking); any other
/// glob segment must match exactly one path segment via [`segment_match`]. Recursion depth
/// is bounded by the number of path segments in a repo-relative path (at most a few dozen in
/// practice), so this never risks a stack overflow on real input.
fn glob_match_segments(glob_segs: &[&str], path_segs: &[&str]) -> bool {
    match glob_segs.first() {
        None => path_segs.is_empty(),
        Some(&"**") => {
            // Try consuming zero path segments (the rest of the glob must match the rest of
            // the path from here), then try consuming one-and-recurse (the classic
            // "**" backtrack) until the path is exhausted.
            if glob_match_segments(&glob_segs[1..], path_segs) {
                return true;
            }
            match path_segs.split_first() {
                Some((_, rest)) => glob_match_segments(glob_segs, rest),
                None => false,
            }
        }
        Some(seg) => match path_segs.split_first() {
            Some((p, rest)) => segment_match(seg, p) && glob_match_segments(&glob_segs[1..], rest),
            None => false,
        },
    }
}

/// Match one path segment against one glob segment containing zero or more `*` wildcards.
fn segment_match(glob_seg: &str, path_seg: &str) -> bool {
    // Split the glob segment on '*'; the path segment must contain each literal piece, in
    // order, with the first/last piece anchored (unless the glob starts/ends with '*').
    let parts: Vec<&str> = glob_seg.split('*').collect();
    if parts.len() == 1 {
        return glob_seg == path_seg;
    }
    let mut cursor = 0usize;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            if !path_seg[cursor..].starts_with(part) {
                return false;
            }
            cursor += part.len();
        } else if i == parts.len() - 1 {
            if !path_seg[cursor..].ends_with(part) {
                return false;
            }
            // No cursor advance needed — this is the last piece.
        } else {
            match path_seg[cursor..].find(part) {
                Some(rel) => cursor += rel + part.len(),
                None => return false,
            }
        }
    }
    true
}

/// The registry of every native architectural checker this build ships. Callers select by
/// intersecting each checker's [`ArchChecker::rule_ids`] against their own armed/selected
/// rule set — the registry itself does no filtering.
pub fn all_checkers() -> Vec<Box<dyn ArchChecker>> {
    let mut checkers: Vec<Box<dyn ArchChecker>> = vec![
        Box::new(crate::supabase::rls_checker::SupabaseRlsChecker),
        Box::new(crate::supabase::search_path_checker::SupabaseFnSearchPathChecker),
        Box::new(crate::supabase::service_role_client_checker::SupabaseServiceRoleClientChecker),
        Box::new(crate::supabase::dynamic_sql_exec_checker::DynamicSqlExecInjectionChecker),
        Box::new(crate::supabase::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker),
        Box::new(crate::supabase::cross_tenant_definer_read_checker::CrossTenantDefinerReadChecker),
        Box::new(crate::python_testing::PythonTestFileNamingChecker),
        Box::new(crate::ui_dates::UtcDatesChecker),
        Box::new(crate::handler_no_db_checker::HandlerNoDbChecker),
        Box::new(crate::import_boundary_checker::ImportBoundaryChecker),
        Box::new(crate::strict_layering_call_checker::StrictLayeringCallChecker),
        Box::new(crate::resource_lifecycle_checker::ResourceLifecycleChecker),
        Box::new(crate::weak_randomness_checker::WeakTokenRandomnessChecker),
        Box::new(crate::ai_reviewer_injection_checker::AiReviewerInjectionChecker),
        Box::new(crate::query_grammar_injection_checker::QueryGrammarInjectionChecker),
        Box::new(crate::one_import_path_checker::OneImportPathChecker),
        Box::new(crate::shared_constant_checker::SharedConstantChecker),
        Box::new(crate::dead_code_checker::DeadCodeChecker),
        Box::new(crate::react_hooks_lint_checker::ReactHooksLintChecker),
        Box::new(crate::state_shape_checker::StateShapeChecker),
        Box::new(crate::effect_cleanup_checker::EffectCleanupChecker),
        Box::new(crate::needless_complexity_checker::NeedlessComplexityChecker),
        Box::new(crate::test_assertion_checker::TestAssertionChecker),
        Box::new(crate::firebase::FirebaseRulesChecker::default()),
        Box::new(crate::firebase::FirebaseFunctionsChecker),
        Box::new(crate::firebase::FirebaseAdminSdkClientChecker),
        Box::new(crate::firebase::FirebaseRulesTestsChecker),
    ];
    // The `ai-app` pattern rules register in their own list, one line each (#371).
    checkers.extend(crate::ai_app::patterns::checkers());
    checkers
}

/// Every rule id a FULLY-DETERMINISTIC registered checker answers — the set the
/// LLM-exclusion filter (scan wiring, `crates/server/src/onboard.rs`) subtracts from the
/// AI-audit prompt, mirroring how `camerata_gateway::lookup_arm` already excludes
/// gate-arm-covered rules there. Checkers that opt into
/// [`ArchChecker::advisory_coexisting`] are deliberately EXCLUDED from this set — their rule
/// ids stay in the LLM prompt alongside the native checker's `needs-review` finding (D3).
pub fn all_checker_rule_ids() -> std::collections::HashSet<&'static str> {
    all_checkers()
        .iter()
        .filter(|c| !c.advisory_coexisting())
        .flat_map(|c| c.rule_ids().iter().copied())
        .collect()
}

/// The PER-REPO, D3-config-aware sibling of [`all_checker_rule_ids`]: the set of rule ids a
/// registered checker answers deterministically FOR THIS SPECIFIC `repo` — the set
/// `onboard::audit_repos` subtracts from THAT repo's LLM-audit prompt (see
/// `docs/design/2026-07-27_ast-extractor-layer.md` §0 D3). A checker is excluded from this
/// set (its ids stay LLM-advisory for this repo) when EITHER:
/// - it opts into [`ArchChecker::advisory_coexisting`] (the existing D3 exception, e.g.
///   `ResourceLifecycleChecker`'s spawn facet, which is `needs-review` ALWAYS by the rule's
///   own design, not just when config is missing), OR
/// - it's config-gated and `repo` doesn't carry the config it needs
///   ([`ArchChecker::config_unsatisfied_for`] returns `true`).
///
/// Until a config-gated checker is registered (Pass 4b-2's `ImportBoundaryChecker`), this is
/// identical to [`all_checker_rule_ids`] for every repo — the mechanism is proven here via a
/// unit-test-only dummy checker (see the tests module) so 4b-2 has a load-bearing contract to
/// build against, not just a design doc.
pub fn checker_rule_ids_for_repo(repo: &RepoView<'_>) -> std::collections::HashSet<&'static str> {
    all_checkers()
        .iter()
        .filter(|c| !c.advisory_coexisting())
        .filter(|c| !c.config_unsatisfied_for(repo))
        .flat_map(|c| c.rule_ids().iter().copied())
        .collect()
}

/// Whether ANY registered checker in [`all_checkers`] answers `rule_id` at all — i.e. the
/// corpus id has a REAL implementation somewhere in this registry, independent of whether
/// that implementation currently produces a credited deterministic verdict for any
/// particular repo. Deliberately ignores both [`ArchChecker::advisory_coexisting`] and
/// [`ArchChecker::config_unsatisfied_for`]: this answers "does a checker exist for this id at
/// all" (a build-time, repo-independent fact), not "did it run for this repo this scan".
///
/// This is the fact the scan-time ledger (`onboard::audit_repos`, `scan_ledger::ScanLedger::
/// note_config_gated_rule`) needs to tell apart two very differently-shaped "no credited
/// channel" outcomes for a CI-tier rule: a genuine phantom (no checker was ever written for
/// this id — the W4 "no wired detector" case) versus a rule a real checker DOES answer, that
/// simply didn't produce a credited verdict for THIS repo (missing `.camerata/
/// architecture.toml`, for a config-gated checker). The latter deserves an honest
/// "config-gated, reviewed semantically instead" disclosure; the former does not — there is
/// nothing to disclose beyond "this rule has no detector yet," which the semantic pass
/// already covers silently (W4).
pub fn any_registered_checker_answers(rule_id: &str) -> bool {
    all_checkers()
        .iter()
        .any(|c| c.rule_ids().contains(&rule_id))
}

/// The LEDGER-CREDIT sibling of [`checker_rule_ids_for_repo`]: the set of rule ids a
/// registered checker answers deterministically FOR THIS SPECIFIC `repo`, for the purpose of
/// "did a real detector run and produce a trustworthy verdict here" — NOT "should this id be
/// subtracted from the LLM-advisory prompt" (that is what `checker_rule_ids_for_repo` answers,
/// and the two questions diverge for exactly one case today).
///
/// The divergence: a checker that opts into [`ArchChecker::advisory_coexisting`] (today only
/// `ResourceLifecycleChecker` / `ARCH-RESOURCE-LIFECYCLE-1`) is excluded from
/// `checker_rule_ids_for_repo` ON PURPOSE, so its rule id stays eligible for an independent
/// model read even though a native checker also runs over it (D3). But the checker's own run
/// is still completely real and deterministic — it is NOT config-gated, it runs unconditionally
/// whenever armed and applicable, and its findings are genuine. A caller asking "did a
/// detector run for this repo" (the scan-time ledger's `detector_channel` classification,
/// `mechanical_gate::detector_channel`'s channel 1) must credit that real run; reusing the
/// LLM-prompt-subtraction set there was an accounting bug — it made a checker that
/// unconditionally executes and found real violations misclassify as "no wired detector"
/// whenever its findings didn't happen to also get a semantic-phase recording. This function
/// is that corrected set: identical to `checker_rule_ids_for_repo` EXCEPT it does not filter
/// out `advisory_coexisting` checkers — only [`ArchChecker::config_unsatisfied_for`] can
/// exclude a checker's ids here, since that is the only fact ("this checker genuinely could
/// not answer for this repo") the ledger's detector-channel credit actually depends on.
pub fn ledger_detector_rule_ids_for_repo(
    repo: &RepoView<'_>,
) -> std::collections::HashSet<&'static str> {
    all_checkers()
        .iter()
        .filter(|c| !c.config_unsatisfied_for(repo))
        .flat_map(|c| c.rule_ids().iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_match_exact_file() {
        assert!(glob_match("supabase/config.toml", "supabase/config.toml"));
        assert!(!glob_match(
            "supabase/config.toml",
            "supabase/config.toml.bak"
        ));
    }

    #[test]
    fn glob_match_star_within_segment() {
        assert!(glob_match(
            "supabase/migrations/*.sql",
            "supabase/migrations/20240101000000_init.sql"
        ));
        assert!(!glob_match(
            "supabase/migrations/*.sql",
            "supabase/migrations/nested/20240101000000_init.sql"
        ));
        assert!(!glob_match(
            "supabase/migrations/*.sql",
            "supabase/migrations/20240101000000_init.sql.bak"
        ));
    }

    #[test]
    fn glob_match_rejects_different_segment_count() {
        assert!(!glob_match("supabase/*.sql", "a/b/c.sql"));
    }

    #[test]
    fn any_file_matches_globs_true_and_false() {
        let files = vec![
            ("README.md".to_string(), String::new()),
            (
                "supabase/migrations/20240101000000_init.sql".to_string(),
                String::new(),
            ),
        ];
        let globs = ["supabase/migrations/*.sql", "supabase/config.toml"];
        assert!(any_file_matches_globs(&globs, &files));

        let files_no_supabase = vec![("README.md".to_string(), String::new())];
        assert!(!any_file_matches_globs(&globs, &files_no_supabase));
    }

    #[test]
    fn checker_applies_gates_on_interest_globs() {
        struct Dummy;
        impl ArchChecker for Dummy {
            fn rule_ids(&self) -> &'static [&'static str] {
                &["DUMMY-1"]
            }
            fn interest_globs(&self) -> &'static [&'static str] {
                &["supabase/config.toml"]
            }
            fn check(&self, _repo: &RepoView<'_>) -> Vec<ArchViolation> {
                Vec::new()
            }
        }
        let checker = Dummy;
        let empty: Vec<(String, String)> = Vec::new();
        assert!(!checker_applies(&checker, &empty));
        let with_file = vec![("supabase/config.toml".to_string(), String::new())];
        assert!(checker_applies(&checker, &with_file));
    }

    /// The seam change (`ViolationGrade`) must not change any checker that existed before it:
    /// every one still emits `Defect` for a plain fault. Behavioural half: real checkers over a
    /// minimal violating fixture each. Source half, below: no checker constructs another grade as
    /// a fixed one. A checker whose rule text calls a case correct or not determined picks the
    /// grade per case, and its own tests pin each.
    #[test]
    fn existing_checkers_still_emit_the_defect_grade() {
        let files = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(p, c)| (p.to_string(), c.to_string()))
                .collect()
        };
        type Case = (Box<dyn ArchChecker>, Vec<(String, String)>);
        let cases: Vec<Case> = vec![
            (
                Box::new(crate::python_testing::PythonTestFileNamingChecker),
                files(&[
                    ("pytest.ini", "[pytest]\n"),
                    ("tests/testfoo.py", "def test_foo():\n    assert True\n"),
                ]),
            ),
            (
                Box::new(crate::ui_dates::UtcDatesChecker),
                files(&[(
                    "supabase/functions/mail/index.ts",
                    "const s = createdAt.toLocaleDateString();\n",
                )]),
            ),
            (
                Box::new(crate::weak_randomness_checker::WeakTokenRandomnessChecker),
                files(&[(
                    "src/auth/access.ts",
                    "const accessToken = Math.random().toString(36);\n",
                )]),
            ),
            (
                Box::new(crate::supabase::rls_checker::SupabaseRlsChecker),
                files(&[(
                    "supabase/migrations/20240101000000_init.sql",
                    "create table public.profiles (id uuid primary key);\n",
                )]),
            ),
        ];
        for (checker, fixture) in &cases {
            let view = RepoView {
                spec: "t/r",
                files: fixture,
                highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
            };
            let violations = checker.check(&view);
            assert!(
                !violations.is_empty(),
                "fixture must violate {:?}",
                checker.rule_ids()
            );
            for v in &violations {
                assert_eq!(v.grade, ViolationGrade::Defect, "{}", v.rule_id);
            }
        }
    }

    /// Every `grade:` a checker constructs is `Defect`, outside the Firebase module and two
    /// allowances: the AI browser rule may also construct `NotAssessed` (a call it cannot place,
    /// #371), and the row level security checker one `NotAssessed` and one `Review` (a Supabase
    /// settings file that cannot be read, so which schemas are exposed is not known, #1638).
    /// Counts the sites so a refactor that makes the scan see nothing fails instead of passing
    /// vacuously.
    #[test]
    fn no_pre_existing_checker_constructs_a_non_defect_grade() {
        fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if path.file_name().is_some_and(|n| n == "firebase") {
                        continue;
                    }
                    rs_files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rs_files(&root, &mut files);
        let (mut defect_sites, mut not_assessed_sites, mut other) = (0usize, 0usize, Vec::new());
        let mut settings_sites = Vec::new();
        for file in files {
            // This file names the other grades in its own tests and docs.
            if file.ends_with("arch_checker.rs") || file.ends_with("arch_check_runner.rs") {
                continue;
            }
            let not_assessed_allowed = file.ends_with("ai_app/patterns/browser_provider.rs");
            let settings_allowed = file.ends_with("supabase/rls_checker.rs");
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            for (i, line) in text.lines().enumerate() {
                if let Some(rest) = line.trim().strip_prefix("grade: ViolationGrade::") {
                    if rest.starts_with("Defect") {
                        defect_sites += 1;
                    } else if not_assessed_allowed && rest.starts_with("NotAssessed") {
                        not_assessed_sites += 1;
                    } else if settings_allowed {
                        settings_sites.push(rest.trim_end_matches(',').to_string());
                    } else {
                        other.push(format!("{}:{}", file.display(), i + 1));
                    }
                }
            }
        }
        assert!(defect_sites >= 25, "scan saw only {defect_sites} sites");
        assert_eq!(
            not_assessed_sites, 1,
            "the browser rule's one NotAssessed site, seen by the scan"
        );
        settings_sites.sort();
        assert_eq!(
            settings_sites,
            ["NotAssessed", "Review"],
            "the row level security checker's two sites for unreadable settings"
        );
        assert!(
            other.is_empty(),
            "non-Defect grades outside firebase: {other:?}"
        );
    }

    #[test]
    fn all_checkers_registry_covers_expected_rule_ids() {
        let ids = all_checker_rule_ids();
        for expected in [
            "SUPABASE-RLS-ENABLED-1",
            "SUPABASE-RLS-NO-POLICY-1",
            "SUPABASE-FUNC-SEARCH-PATH-1",
            "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1",
            "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
            "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
            "PYTHON-TESTING-FILE-NAMING-1",
            "UI-UTC-DATES-1",
            "SEC-NO-WEAK-TOKEN-RANDOMNESS-1",
            "SEC-NO-AI-REVIEWER-INSTRUCTIONS-1",
            "SEC-NO-QUERY-GRAMMAR-INJECTION-1",
            "ARCH-ONE-IMPORT-PATH-1",
            "ARCH-SHARED-CONSTANT-1",
            "ARCH-DEAD-CODE-1",
            "UI-REACT-HOOKS-LINT-1",
            "STYLE-NEEDLESS-COMPLEXITY-1",
        ] {
            assert!(
                ids.contains(expected),
                "missing {expected} from registry: {ids:?}"
            );
        }
        // ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 / ARCH-API-DTOS-1 / ARCH-STRICT-LAYERING-1
        // (`ImportBoundaryChecker` + Pass 4c's `StrictLayeringCallChecker`) and
        // `HandlerNoDbChecker` don't opt into
        // `advisory_coexisting` (they're fully deterministic once configured, per-repo), so
        // this STATIC set — which has no per-repo config awareness — still contains them. The
        // PER-REPO D3 gate lives in `config_unsatisfied_for` / `checker_rule_ids_for_repo`
        // instead (see the tests further below and each checker's own registry test).
        for gated in [
            "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
            "ARCH-API-DTOS-1",
            "ARCH-STRICT-LAYERING-1",
        ] {
            assert!(
                ids.contains(gated),
                "missing {gated} from the static registry: {ids:?}"
            );
        }
    }

    #[test]
    fn all_checker_rule_ids_excludes_advisory_coexisting_checkers() {
        // ARCH-RESOURCE-LIFECYCLE-1 (D3): the spawn-facet checker is `needs-review` ALWAYS by
        // the rule's own design (not just when config is missing), so it must NOT be
        // subtracted from the LLM-advisory prompt, even though a native checker registers and
        // runs over it — see `resource_lifecycle_checker::ResourceLifecycleChecker`.
        let ids = all_checker_rule_ids();
        assert!(
            !ids.contains("ARCH-RESOURCE-LIFECYCLE-1"),
            "ARCH-RESOURCE-LIFECYCLE-1 must stay LLM-advisory-eligible per D3: {ids:?}"
        );
        // W29 Wave D: the deterministic edge of a rule whose judgment half the semantic pass
        // still reads.
        assert!(
            !ids.contains("UI-STATE-SHAPE-1"),
            "UI-STATE-SHAPE-1 must stay LLM-advisory-eligible: {ids:?}"
        );
        assert!(any_registered_checker_answers("UI-STATE-SHAPE-1"));
        // 22e: "asserts only a stub" is the judgment half the semantic pass keeps.
        assert!(
            !ids.contains("TESTING-MEANINGFUL-ASSERTION-1"),
            "TESTING-MEANINGFUL-ASSERTION-1 must stay LLM-advisory-eligible: {ids:?}"
        );
        assert!(any_registered_checker_answers(
            "TESTING-MEANINGFUL-ASSERTION-1"
        ));
        // The effect-cleanup checker proves one shape (work started with no returned cleanup);
        // one-shot timers, observers and widgets are the judgment half the semantic pass keeps.
        assert!(
            !ids.contains("JAVASCRIPT-REACT-EFFECT-CLEANUP-1"),
            "JAVASCRIPT-REACT-EFFECT-CLEANUP-1 must stay LLM-advisory-eligible: {ids:?}"
        );
        assert!(any_registered_checker_answers(
            "JAVASCRIPT-REACT-EFFECT-CLEANUP-1"
        ));
        // But the checker IS registered and DOES answer the rule id (just excluded from
        // this particular subtraction set).
        let all_ids: std::collections::HashSet<&str> = all_checkers()
            .iter()
            .flat_map(|c| c.rule_ids().iter().copied())
            .collect();
        assert!(
            all_ids.contains("ARCH-RESOURCE-LIFECYCLE-1"),
            "checker must still be registered: {all_ids:?}"
        );
    }

    // ── `**` glob support (Pass 4a seam amendment) ──────────────────────────────

    #[test]
    fn glob_match_double_star_matches_zero_leading_segments() {
        assert!(glob_match("**/tests/**/*.py", "tests/test_foo.py"));
    }

    #[test]
    fn glob_match_double_star_matches_multiple_leading_and_trailing_segments() {
        assert!(glob_match(
            "**/tests/**/*.py",
            "a/b/tests/sub/dir/test_foo.py"
        ));
    }

    #[test]
    fn glob_match_double_star_does_not_match_a_similarly_named_segment() {
        // "testsuite" must NOT satisfy a literal "tests" segment — ** spans whole segments,
        // it never does a substring match within one.
        assert!(!glob_match("**/tests/**/*.py", "testsuite/test_foo.py"));
    }

    #[test]
    fn glob_match_double_star_trailing_matches_everything_remaining() {
        assert!(glob_match("src/**", "src/a/b/c.rs"));
        assert!(glob_match("src/**", "src/top.rs"));
    }

    #[test]
    fn glob_match_double_star_alone_matches_empty_and_nonempty() {
        assert!(glob_match("**", "anything/at/all.rs"));
        assert!(glob_match("**", "single.rs"));
    }

    // ── D3: config-aware degradation (Pass 4b-1) ────────────────────────────────
    //
    // No REAL checker is config-gated yet (Pass 4b-2's `ImportBoundaryChecker` will be the
    // first) — this dummy proves the `checker_rule_ids_for_repo` mechanism itself: a
    // config-gated checker is excluded from the per-repo deterministic set ONLY when the
    // repo's `.camerata/architecture.toml` is present, and stays advisory-eligible otherwise.

    struct DummyConfigGatedChecker;
    impl ArchChecker for DummyConfigGatedChecker {
        fn rule_ids(&self) -> &'static [&'static str] {
            &["DUMMY-CONFIG-GATED-1"]
        }
        fn interest_globs(&self) -> &'static [&'static str] {
            &["**/*.ts"]
        }
        fn check(&self, _repo: &RepoView<'_>) -> Vec<ArchViolation> {
            Vec::new()
        }
        fn config_unsatisfied_for(&self, repo: &RepoView<'_>) -> bool {
            crate::architecture_config::architecture_config_from_files(repo.files)
                .ok()
                .flatten()
                .is_none()
        }
    }

    #[test]
    fn config_gated_checker_excluded_when_repo_config_present() {
        let files = vec![(
            ".camerata/architecture.toml".to_string(),
            "version = 1\n".to_string(),
        )];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        assert!(!DummyConfigGatedChecker.config_unsatisfied_for(&repo));
    }

    #[test]
    fn config_gated_checker_stays_advisory_when_repo_config_absent() {
        let files: Vec<(String, String)> = vec![("src/a.ts".to_string(), String::new())];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        assert!(DummyConfigGatedChecker.config_unsatisfied_for(&repo));
    }

    #[test]
    fn checker_rule_ids_for_repo_drops_the_real_config_gated_checkers_ids_when_unconfigured() {
        // Pass 4b-2 landed a REAL config-gated checker (`ImportBoundaryChecker`): for a repo
        // with no `.camerata/architecture.toml`, its three rule ids must be MISSING from the
        // per-repo set even though they're present in the static set (see
        // `all_checkers_registry_covers_expected_rule_ids` above) — this is exactly the
        // divergence `checker_rule_ids_for_repo` exists to compute.
        let files: Vec<(String, String)> = vec![("README.md".to_string(), String::new())];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        let per_repo = checker_rule_ids_for_repo(&repo);
        let static_set = all_checker_rule_ids();
        for gated in [
            "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
            "ARCH-API-DTOS-1",
            "ARCH-STRICT-LAYERING-1",
        ] {
            assert!(
                static_set.contains(gated),
                "{gated} missing from static set: {static_set:?}"
            );
            assert!(
                !per_repo.contains(gated),
                "{gated} must be excluded per-repo when unconfigured: {per_repo:?}"
            );
        }
    }

    #[test]
    fn checker_rule_ids_for_repo_matches_static_set_when_every_config_gated_checker_is_satisfied() {
        // The SAME repo, but WITH a `.camerata/architecture.toml` that satisfies every
        // config-gated checker registered as of Pass 4c: `ImportBoundaryChecker` (presence-only),
        // `HandlerNoDbChecker` (a "handlers" layer + non-empty `[db].handles`), and
        // `StrictLayeringCallChecker` (a `[db]` section) — now every registered
        // NON-advisory-coexisting checker answers deterministically, so the per-repo set
        // equals the static set again. `ResourceLifecycleChecker` (`advisory_coexisting`) is
        // filtered out of BOTH sets identically, so it never breaks this equality.
        let cfg = r#"
version = 1
[layers]
handlers = ["src/routes/**"]
repositories = ["src/repositories/**"]
[imports]
handlers = []
repositories = []
[db]
handles = ["db"]
allowed_in = ["repositories"]
"#;
        // A source file too: `DeadCodeChecker` answers only for a repo that has source in a
        // language it reads (`config_unsatisfied_for`), so the config alone is not "satisfied".
        // Likewise `ReactHooksLintChecker` answers only for a React repo whose lint setup it
        // can read; a React manifest and a component, with no ESLint configuration, is a
        // (reportable) answer.
        let files: Vec<(String, String)> = vec![
            (".camerata/architecture.toml".to_string(), cfg.to_string()),
            ("src/app.ts".to_string(), String::new()),
            ("src/App.jsx".to_string(), String::new()),
            (
                "package.json".to_string(),
                r#"{"dependencies":{"react":"18"}}"#.to_string(),
            ),
            // The Firebase checkers answer only for a repo that has what they read: an
            // Admin SDK import, and a deployed rules file (the conventional name, with no
            // `firebase.json`, is assessed).
            (
                "server/admin.ts".to_string(),
                "import admin from \"firebase-admin\";\n".to_string(),
            ),
            ("firestore.rules".to_string(), String::new()),
        ];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        assert_eq!(checker_rule_ids_for_repo(&repo), all_checker_rule_ids());
    }

    // ── `any_registered_checker_answers` / `ledger_detector_rule_ids_for_repo` ──────────
    //
    // The corpus ids a real scan misclassified as "no wired detector" even though each
    // has a registered checker: `ARCH-API-DTOS-1`,
    // `ARCH-STRICT-LAYERING-1`, `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` (all config-gated — their
    // checkers answer nothing without `.camerata/architecture.toml`) and
    // `ARCH-RESOURCE-LIFECYCLE-1` (not config-gated at all — its checker always runs; it was
    // excluded from ledger credit only because the ledger reused the wrong set).

    const REAL_DETECTOR_RULES: [&str; 4] = [
        "ARCH-STRICT-LAYERING-1",
        "ARCH-API-DTOS-1",
        "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
        "ARCH-RESOURCE-LIFECYCLE-1",
    ];

    #[test]
    fn any_registered_checker_answers_is_true_for_every_one_of_the_real_detector_rules() {
        for id in REAL_DETECTOR_RULES {
            assert!(
                any_registered_checker_answers(id),
                "{id} has a registered checker in all_checkers() — any_registered_checker_answers must be true"
            );
        }
    }

    #[test]
    fn any_registered_checker_answers_is_false_for_a_genuine_phantom_rule() {
        // A corpus id with NO checker anywhere in the registry (the W4 "no wired detector"
        // shape this function must NOT also flag) — contrast with the five above.
        assert!(!any_registered_checker_answers(
            "RUBY-FROZEN-STRING-LITERAL-1"
        ));
        assert!(!any_registered_checker_answers(
            "NOT-A-REAL-RULE-ID-AT-ALL-1"
        ));
    }

    #[test]
    fn ledger_detector_rule_ids_for_repo_still_excludes_the_config_gated_rules_when_unconfigured() {
        // Unlike `advisory_coexisting`, `config_unsatisfied_for` IS still respected here — a
        // genuinely config-gated checker that emits nothing without its config must NOT be
        // ledger-credited just because this function stops filtering on advisory_coexisting.
        let files: Vec<(String, String)> = vec![("README.md".to_string(), String::new())];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        let ledger_ids = ledger_detector_rule_ids_for_repo(&repo);
        for gated in [
            "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
            "ARCH-API-DTOS-1",
            "ARCH-STRICT-LAYERING-1",
        ] {
            assert!(
                !ledger_ids.contains(gated),
                "{gated} is genuinely config-gated (checker emits nothing without config) — \
                 must stay excluded from ledger credit when unconfigured: {ledger_ids:?}"
            );
        }
    }

    #[test]
    fn ledger_detector_rule_ids_for_repo_includes_resource_lifecycle_even_when_unconfigured() {
        // THE divergence from `checker_rule_ids_for_repo`: `ResourceLifecycleChecker` is not
        // config-gated at all (its `config_unsatisfied_for` is the trait default `false`), so
        // it must be ledger-credited unconditionally — proving the ledger no longer
        // misclassifies this rule as having no wired detector just because its checker is
        // ALSO kept LLM-advisory-eligible.
        let files: Vec<(String, String)> = vec![("README.md".to_string(), String::new())];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        let ledger_ids = ledger_detector_rule_ids_for_repo(&repo);
        assert!(
            ledger_ids.contains("ARCH-RESOURCE-LIFECYCLE-1"),
            "ARCH-RESOURCE-LIFECYCLE-1's checker is unconditional, not config-gated — must be \
             ledger-credited even with no architecture config present: {ledger_ids:?}"
        );
        // Sanity: the OTHER function (LLM-prompt-subtraction) still excludes it — the two
        // functions must genuinely diverge here, not coincidentally agree.
        assert!(!checker_rule_ids_for_repo(&repo).contains("ARCH-RESOURCE-LIFECYCLE-1"));
    }

    #[test]
    fn ledger_detector_rule_ids_for_repo_includes_all_four_config_gated_rules_once_configured() {
        let cfg = r#"
version = 1
[layers]
handlers = ["src/routes/**"]
repositories = ["src/repositories/**"]
[imports]
handlers = []
repositories = []
[db]
handles = ["db"]
allowed_in = ["repositories"]
"#;
        let files: Vec<(String, String)> =
            vec![(".camerata/architecture.toml".to_string(), cfg.to_string())];
        let repo = RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        let ledger_ids = ledger_detector_rule_ids_for_repo(&repo);
        for id in REAL_DETECTOR_RULES {
            assert!(
                ledger_ids.contains(id),
                "{id} must be ledger-credited once this repo's architecture config satisfies \
                 every config-gated checker: {ledger_ids:?}"
            );
        }
    }

    // ── ARCH-DEAD-CODE-1: per-repo applicability ─────────────────────────────

    #[test]
    fn dead_code_rule_is_answered_deterministically_only_for_a_repo_with_source_in_a_language_it_reads(
    ) {
        let id = "ARCH-DEAD-CODE-1";
        let files_of = |paths: &[&str]| -> Vec<(String, String)> {
            paths
                .iter()
                .map(|p| (p.to_string(), String::new()))
                .collect()
        };
        for source in ["src/a.ts", "app/a.py", "src/lib.rs", "web/a.jsx"] {
            let f = files_of(&[source]);
            let repo = RepoView {
                spec: "t/r",
                files: &f,
                highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
            };
            assert!(
                checker_rule_ids_for_repo(&repo).contains(id),
                "{source}: the id is subtracted from the advisory prompt"
            );
        }
        // A Java service with YAML config matches the checker's context globs, but a clean
        // result there would read as "no dead code". It stays advisory instead.
        let java = files_of(&["src/Main.java", "config/app.yml"]);
        let repo = RepoView {
            spec: "t/r",
            files: &java,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        };
        assert!(!checker_rule_ids_for_repo(&repo).contains(id));
        assert!(!ledger_detector_rule_ids_for_repo(&repo).contains(id));
        assert!(any_registered_checker_answers(id));
    }
}
