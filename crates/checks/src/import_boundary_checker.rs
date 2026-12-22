//! `ImportBoundaryChecker`: Pass 4b-2 — the first config-gated checker on the AST-extractor
//! layer (`docs/design/2026-07-27_ast-extractor-layer.md` §4 Group C). Builds the intra-repo
//! import graph ONCE ([`crate::extract::resolver::build_import_graph`]) and answers three
//! rule ids over it plus the `.camerata/architecture.toml` boundary map (Pass 4b-1):
//!
//! - `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` — any import edge whose target layer is not in the
//!   source layer's `[imports]` allow-list.
//! - `ARCH-API-DTOS-1` — a `[dtos].controllers` file importing a `[dtos].domain_types` file
//!   (config-gated on the OPTIONAL `[dtos]` section — the rule TOML's own `default = false`
//!   means this facet stays silent for any repo that hasn't opted in, config-present or not).
//! - `ARCH-STRICT-LAYERING-1` (IMPORT FACET ONLY) — a file in a declared layer importing a
//!   DB-client package (a `[db].handles` token match) outside `[db].allowed_in`. The
//!   CALL-SITE facet (`db.query(...)` inside a handler body) is Pass 4c, not this checker.
//!
//! # D3: config-presence-only gate (this pass's simplification)
//!
//! [`ArchChecker::config_unsatisfied_for`] answers a SINGLE bool per checker (the trait's
//! existing shape, Pass 4b-1) — it cannot express "satisfied for rule A, unsatisfied for rule
//! B" within one repo. This checker resolves that by gating on ONE fact: does
//! `.camerata/architecture.toml` exist and parse for this repo? If yes, all three rule ids are
//! excluded from the LLM-advisory prompt for this repo; if no (absent OR malformed — the
//! config module's own contract says treat `Err` like `Ok(None)`), all three stay advisory.
//!
//! This is a KNOWN coarsening for `ARCH-API-DTOS-1` specifically: a repo that configures
//! `[layers]`/`[imports]` but never opts into `[dtos]` will have `ARCH-API-DTOS-1` excluded
//! from the LLM prompt even though this checker emits zero verdicts for it (no `[dtos]`
//! section to check against — see `check_api_dtos` below, which silently no-ops when
//! `cfg.dtos` is `None`). Flagged in the "Pass 4b-2 landed" design-doc note as a refinement
//! candidate (per-rule-id `config_unsatisfied_for` granularity) for a later pass — not fixed
//! here, per this pass's explicit framing as a config presence/absence gate.
//!
//! # A4: inference replaces the all-or-nothing config gate (Pass-1 W4)
//!
//! The gate above meant `check` returned ZERO findings for any repo without
//! `.camerata/architecture.toml` — which is every brownfield client repo, since that file is
//! Camerata's own config format. `check` now falls back to
//! [`crate::architecture_config::architecture_config_or_inferred`], a layer map derived from
//! the repo's own directory layout under positive evidence (see that module's inference
//! section for the three constraints). An inferred map enables exactly ONE facet,
//! `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`, narrowed to UPWARD edges and softened to `medium` with
//! the inference stated in the message. `ARCH-API-DTOS-1` (opt-in by its own TOML) and
//! `ARCH-STRICT-LAYERING-1` (needs `[db].handles`, which could only be inferred by
//! substring-matching a DB-client keyword list) stay authored-config-only.
//!
//! An inferred layer is only a folder name. It counts as a layer of the app when at least two
//! thirds of the app's database calls go through it (#1707, A2: the measure of conventions, owner
//! direction on #1221). See `DbCalls`. An app that keeps most of its calls in its handlers and has
//! one `repositories/` file has no boundary, so nothing is reported. An app whose database calls
//! this module cannot read is not judged here either: the semantic read still is.
//!
//! [`ArchChecker::config_unsatisfied_for`] still answers on the AUTHORED config alone, on
//! purpose: it feeds the ledger's detector-channel credit, and an inferred verdict must not be
//! recorded as the config-confirmed deterministic check the rule's enforcement tier promises.
//! The honest outcome for an inferred run is what the ledger already models — a `coverage_note`
//! plus a semantic read, now with real deterministic findings alongside instead of silence.
//!
//! # Why `[db].tx_flow_control_in` is ALSO exempted from the import facet
//!
//! The rule TOML's own directive carves out "transaction flow control belongs in services" —
//! a service wrapping a repository call in `db.transaction(...)` legitimately needs to IMPORT
//! the DB client to do that. The design table names this exemption for the Group-D CALL
//! facet; a bare import-facet check with no matching exemption would flag that same
//! legitimate service's import even though its call-site is fine, defeating the option's
//! whole purpose. This checker therefore unions `[db].allowed_in` and
//! `[db].tx_flow_control_in` for its own (import-only) verdict — a deliberate, documented
//! widening beyond the design table's literal wording, revisited once Pass 4c's call-site
//! facet exists and the two can be cross-checked against real fixtures.
//!
//! # False-negative discipline
//!
//! Every lookup that can be ambiguous ([`ArchitectureConfig::layer_for_path`]'s
//! `Err(LayerConflict)`, an unresolved import, a file matching no declared layer) is DROPPED,
//! never flagged — the same contract `resolver` and `layer_for_path` already carry, extended
//! here rather than re-litigated.

use std::collections::{BTreeMap, HashSet};

use crate::arch_checker::{
    matches_any_glob, ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH,
    SEVERITY_MEDIUM,
};
use crate::architecture_config::{
    architecture_config_from_files, architecture_config_or_inferred, inferred_layer_rank,
    ArchitectureConfig, DbConfig, ARCHITECTURE_CONFIG_PATH,
};
use crate::extract;
use crate::extract::paths::is_test_path;
use crate::extract::resolver::{self, ResolvedImport};
use crate::handler_no_db_checker::DEFAULT_DB_HANDLE_MARKERS;

pub const RULE_NO_CROSS_BOUNDARY_IMPORTS: &str = "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1";
pub const RULE_API_DTOS: &str = "ARCH-API-DTOS-1";
pub const RULE_STRICT_LAYERING: &str = "ARCH-STRICT-LAYERING-1";

const RULE_IDS: &[&str] = &[
    RULE_NO_CROSS_BOUNDARY_IMPORTS,
    RULE_API_DTOS,
    RULE_STRICT_LAYERING,
];

/// The source files the v1 extractor layer supports, plus the config files this checker
/// needs to READ from disk on the Layer-2 path (`NativeArchCheckRunner::collect_interest_files`
/// only reads files matching the union of every ARMED checker's `interest_globs` — so the
/// architecture.toml and any tsconfig.json path aliasing the resolver needs must be declared
/// here too, or the Layer-2 gate would silently see this checker as "unconfigured" even when
/// a real config sits on disk).
const INTEREST_GLOBS: &[&str] = &[
    "**/*.rs",
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.py",
    ARCHITECTURE_CONFIG_PATH,
    "tsconfig.json",
    "**/tsconfig.json",
];

pub struct ImportBoundaryChecker;

impl ArchChecker for ImportBoundaryChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        // A4 (Pass-1 W4): fall back to a map INFERRED from the repo's own layout when there is
        // no authored `.camerata/architecture.toml`. A brownfield client repo will never carry
        // that file — it is Camerata's own config format — so abstaining on its absence meant
        // these rules were switched off on literally every repo this product has audited.
        // Still `None` (and still a full abstain) when the authored config is malformed, or
        // when the repo shows too little layering evidence to support any verdict.
        let Some(cfg) = architecture_config_or_inferred(repo.files) else {
            return Vec::new();
        };

        let mut out = Vec::new();
        let graph = resolver::build_import_graph(repo.files);
        let db_calls = if cfg.inferred {
            DbCalls::count(&cfg, repo.files)
        } else {
            DbCalls::default()
        };

        for edge in &graph {
            check_cross_boundary(&cfg, edge, &db_calls, &mut out);
            // Both of the other facets are AUTHORED-CONFIG-ONLY by design; see the module
            // doc's "what inference deliberately does not enable".
            if !cfg.inferred {
                check_api_dtos(&cfg, edge, &mut out);
            }
        }

        if !cfg.inferred {
            check_strict_layering_import_facet(&cfg, repo.files, &mut out);
        }

        out
    }

    /// D3: gate on config PRESENCE (parses + exists) only — see the module doc's "config
    /// presence-only gate" section for why this checker doesn't attempt per-rule-id
    /// granularity here.
    fn config_unsatisfied_for(&self, repo: &RepoView<'_>) -> bool {
        architecture_config_from_files(repo.files)
            .ok()
            .flatten()
            .is_none()
    }
}

/// Names under which a database client is commonly held, beside
/// [`DEFAULT_DB_HANDLE_MARKERS`], with the methods that reach the database when not all do. A
/// receiver matches on a whole dotted segment, never on a part of a word.
const MORE_DB_HANDLES: &[(&str, &[&str])] = &[
    ("prisma", &[]),
    ("knex", &[]),
    ("supabase", &["from", "rpc"]),
    ("supabaseAdmin", &["from", "rpc"]),
    (
        "session",
        &["query", "execute", "scalar", "scalars", "add", "merge"],
    ),
];

fn is_db_call(call: &extract::MethodCall) -> bool {
    call.receiver.split(['.', ':']).any(|segment| {
        DEFAULT_DB_HANDLE_MARKERS.contains(&segment)
            || MORE_DB_HANDLES.iter().any(|(handle, methods)| {
                *handle == segment
                    && (methods.is_empty() || methods.contains(&call.method.as_str()))
            })
    })
}

/// The place of the data layer in [`crate::architecture_config::INFERRED_LAYER_TOKENS`].
const DATA_LAYER_RANK: usize = 2;

/// Work that runs beside the app and reaches past its layers by design: a script, a migration, a
/// seed. The folder `prisma` holds the schema and the seed, unless it stands in the source folder.
fn is_beside_the_app(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    let is_seed = |word: &str| matches!(word, "seed" | "seeds" | "seeder" | "seeders");
    folders
        .iter()
        .any(|f| matches!(*f, "scripts" | "migrations") || is_seed(f))
        || (folders.contains(&"prisma") && !folders.contains(&"src"))
        || file.split(['.', '-', '_']).any(is_seed)
}

/// Where the app's database calls stand, by inferred layer. Tests and the work beside the app are
/// left out, because they reach past the layers by design.
#[derive(Default)]
struct DbCalls {
    by_rank: BTreeMap<usize, usize>,
    total: usize,
}

impl DbCalls {
    fn count(cfg: &ArchitectureConfig, files: &[(String, String)]) -> Self {
        let mut calls = Self::default();
        for (path, content) in files {
            let Some(lang) = extract::lang_for_path(path) else {
                continue;
            };
            if is_test_path(path) || is_beside_the_app(path) {
                continue;
            }
            let here = extract::method_calls(lang, content)
                .iter()
                .filter(|c| is_db_call(c))
                .count();
            calls.total += here;
            if let Ok(Some(rank)) = cfg
                .layer_for_path(path)
                .map(|l| l.and_then(inferred_layer_rank))
            {
                *calls.by_rank.entry(rank).or_default() += here;
            }
        }
        calls
    }

    /// The calls that go through the layer at `rank` or a deeper one. The domain makes no database
    /// calls of its own, so its border is measured by the data layer above it.
    fn through(&self, rank: usize) -> usize {
        self.by_rank
            .range(rank.min(DATA_LAYER_RANK)..)
            .map(|(_, n)| n)
            .sum()
    }

    /// Whether the app has the layer at `rank`: at least two thirds of the calls go through it.
    fn has_layer(&self, rank: usize) -> bool {
        self.total > 0 && self.through(rank) * 3 >= self.total * 2
    }
}

/// `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`: `edge`'s source and target must both classify into a
/// declared layer (an unclassified endpoint, or a [`crate::architecture_config::LayerConflict`]
/// on either side, is dropped — never judged), and the target layer must be in the source
/// layer's `[imports]` allow-list. A source layer with NO `[imports]` entry at all behaves
/// exactly like an explicit empty list (`domain = []` in the design's worked example) — the
/// schema's own semantics are "any edge not explicitly listed is forbidden," so a missing key
/// denies everything, including same-layer imports, unless the project explicitly lists
/// itself as its own allowed target.
///
/// (A4) Under an INFERRED map the verdict is narrowed to UPWARD edges out of a layer the app
/// really has ([`DbCalls::has_layer`]) and softened to `medium`, and the message says the map was inferred and from what. An authored map keeps
/// today's behaviour exactly: every edge not in the allow-list, at `high`.
fn check_cross_boundary(
    cfg: &ArchitectureConfig,
    edge: &ResolvedImport,
    db_calls: &DbCalls,
    out: &mut Vec<ArchViolation>,
) {
    let (Ok(Some(from_layer)), Ok(Some(to_layer))) = (
        cfg.layer_for_path(&edge.from_file),
        cfg.layer_for_path(&edge.to_file),
    ) else {
        return;
    };
    let allowed: &[String] = cfg
        .imports
        .get(from_layer)
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    if allowed.iter().any(|l| l.as_str() == to_layer) {
        return;
    }
    if cfg.inferred {
        // Belt-and-braces: the inferred `[imports]` map is already permissive enough that only
        // an upward edge can reach here, but this makes the narrowing explicit at the point of
        // judgement rather than only implied by how the map was built — so a future change to
        // the inferred map cannot silently widen what an inferred verdict covers.
        let (Some(from_rank), Some(to_rank)) = (
            inferred_layer_rank(from_layer),
            inferred_layer_rank(to_layer),
        ) else {
            return;
        };
        if to_rank >= from_rank || !db_calls.has_layer(from_rank) {
            return;
        }
        out.push(ArchViolation {
            grade: ViolationGrade::Defect,
            rule_id: RULE_NO_CROSS_BOUNDARY_IMPORTS.to_string(),
            file: edge.from_file.clone(),
            line: edge.line,
            object: Some(edge.specifier.clone()),
            severity: SEVERITY_MEDIUM,
            message: format!(
                "\"{}\" (layer \"{from_layer}\") imports \"{}\" (layer \"{to_layer}\") via `{}` \
                 — an UPWARD dependency: \"{to_layer}\" sits closer to the transport boundary \
                 than \"{from_layer}\", so the lower layer depends on the higher one \
                 (ARCH-NO-CROSS-BOUNDARY-IMPORTS-1). NOTE: this repo has no \
                 `.camerata/architecture.toml`, so the layer map was INFERRED from its own \
                 directory layout ({}), and {} of {} database calls go through that part of the \
                 app; only unambiguous upward edges are reported, and an \
                 authored map would let Camerata check the project's actual allowed edges.",
                edge.from_file,
                edge.to_file,
                edge.specifier,
                describe_inferred_layers(cfg),
                db_calls.through(from_rank),
                db_calls.total
            ),
        });
        return;
    }
    let allowed_desc = if allowed.is_empty() {
        "(nothing)".to_string()
    } else {
        allowed.join(", ")
    };
    out.push(ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_NO_CROSS_BOUNDARY_IMPORTS.to_string(),
        file: edge.from_file.clone(),
        line: edge.line,
        object: Some(edge.specifier.clone()),
        severity: SEVERITY_HIGH,
        message: format!(
            "\"{}\" (layer \"{from_layer}\") imports \"{}\" (layer \"{to_layer}\") via `{}` — \
             \"{from_layer}\" may import: {allowed_desc} (ARCH-NO-CROSS-BOUNDARY-IMPORTS-1)",
            edge.from_file, edge.to_file, edge.specifier
        ),
    });
}

/// `handlers -> src/controllers/**, services -> src/services/**` — the evidence an inferred
/// verdict rests on, named in the finding so a reader can check the inference themselves
/// instead of taking it on trust.
fn describe_inferred_layers(cfg: &ArchitectureConfig) -> String {
    cfg.layers
        .iter()
        .map(|(layer, globs)| format!("{layer} -> {}", globs.join(", ")))
        .collect::<Vec<_>>()
        .join("; ")
}

/// `ARCH-API-DTOS-1`: `edge`'s source file matches `[dtos].controllers` and its target matches
/// `[dtos].domain_types`. Silently a no-op when `[dtos]` isn't configured — this is the
/// `default = false` rule; a repo that hasn't opted into a DTO boundary at all gets zero
/// findings for it, exactly like the design table specifies.
fn check_api_dtos(cfg: &ArchitectureConfig, edge: &ResolvedImport, out: &mut Vec<ArchViolation>) {
    let Some(dtos) = &cfg.dtos else {
        return;
    };
    let from_is_controller = matches_any_glob(&glob_refs(&dtos.controllers), &edge.from_file);
    let to_is_domain = matches_any_glob(&glob_refs(&dtos.domain_types), &edge.to_file);
    if !(from_is_controller && to_is_domain) {
        return;
    }
    out.push(ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_API_DTOS.to_string(),
        file: edge.from_file.clone(),
        line: edge.line,
        object: Some(edge.specifier.clone()),
        severity: SEVERITY_HIGH,
        message: format!(
            "\"{}\" (a controller, per [dtos].controllers) imports \"{}\" (a domain type, per \
             [dtos].domain_types) via `{}` — controllers must return dedicated DTOs mapped to and \
             from domain types, not the domain types directly (ARCH-API-DTOS-1)",
            edge.from_file, edge.to_file, edge.specifier
        ),
    });
}

/// `ARCH-STRICT-LAYERING-1` (import facet only): a raw (unresolved) per-file import scan for a
/// `[db].handles` marker — a real DB-client package is typically EXTERNAL (an npm package, a
/// crate), so this deliberately does NOT go through the resolved intra-repo graph the other
/// two facets use. A file whose declared layer is in `[db].allowed_in` OR
/// `[db].tx_flow_control_in` (see the module doc's exemption note) is skipped; every other
/// declared-layer file is scanned for a matching import.
fn check_strict_layering_import_facet(
    cfg: &ArchitectureConfig,
    files: &[(String, String)],
    out: &mut Vec<ArchViolation>,
) {
    let Some(db) = &cfg.db else {
        return;
    };
    let mut exempt: HashSet<&str> = db.allowed_in.iter().map(|s| s.as_str()).collect();
    exempt.extend(db.tx_flow_control_in.iter().map(|s| s.as_str()));

    let markers: Vec<String> = db.handles.iter().map(|h| h.to_ascii_lowercase()).collect();
    if markers.is_empty() {
        return;
    }

    for (path, content) in files {
        let Ok(Some(layer)) = cfg.layer_for_path(path) else {
            continue;
        };
        if exempt.contains(layer) {
            continue;
        }
        let Some(lang) = extract::lang_for_path(path) else {
            continue;
        };
        for imp in extract::imports(lang, content) {
            let Some(marker) = matching_db_marker(&imp.specifier, &markers) else {
                continue;
            };
            out.push(ArchViolation {
                grade: ViolationGrade::Defect,
                rule_id: RULE_STRICT_LAYERING.to_string(),
                file: path.clone(),
                line: imp.line,
                object: Some(imp.specifier.clone()),
                severity: SEVERITY_HIGH,
                message: format!(
                    "\"{path}\" (layer \"{layer}\") imports `{}` — a DB-client package (matches \
                     [db].handles marker \"{marker}\") — direct DB-client imports are only allowed \
                     in layer(s): {} (ARCH-STRICT-LAYERING-1, import facet; the call-site facet is \
                     a separate check)",
                    imp.specifier,
                    allowed_join(db)
                ),
            });
        }
    }
}

fn allowed_join(db: &DbConfig) -> String {
    let mut all: Vec<&str> = db.allowed_in.iter().map(|s| s.as_str()).collect();
    all.extend(db.tx_flow_control_in.iter().map(|s| s.as_str()));
    if all.is_empty() {
        "(nothing)".to_string()
    } else {
        all.join(", ")
    }
}

/// Tokenize `specifier` on any non-alphanumeric/underscore boundary and return the first
/// declared `[db].handles` marker (already lowercased) found as an EXACT token match —
/// deliberately not a raw substring match, so a short marker like `"db"` can never spuriously
/// match an unrelated specifier such as `"database-types"` or `"adobe-something"`. A real
/// DB-client package name is expected to appear as one of its own path/scope segments
/// (`@prisma/client` -> `"prisma"`; `supabase-js` -> `"supabase"`; a bespoke internal
/// `sea_orm` wrapper module -> `"sea_orm"` as a single underscore-preserving token).
fn matching_db_marker(specifier: &str, markers: &[String]) -> Option<String> {
    let lower = specifier.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|s| !s.is_empty())
        .collect();
    markers
        .iter()
        .find(|m| tokens.contains(&m.as_str()))
        .cloned()
}

fn glob_refs(globs: &[String]) -> Vec<&str> {
    globs.iter().map(|s| s.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
        RepoView {
            spec: "test/repo",
            files,
        }
    }

    fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
        pairs
            .into_iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    const LAYERED_CONFIG: &str = r#"
version = 1

[layers]
handlers     = ["src/routes/**"]
services     = ["src/services/**"]
repositories = ["src/repositories/**"]
domain       = ["src/domain/**"]

[imports]
handlers     = ["services", "domain"]
services     = ["repositories", "domain"]
repositories = ["domain"]
domain       = []
"#;

    fn with_config(mut extra: Vec<(&str, &str)>) -> Vec<(String, String)> {
        extra.push((ARCHITECTURE_CONFIG_PATH, LAYERED_CONFIG));
        files(extra)
    }

    // ── req_a4: the config-gated checkers work on a repo with no .camerata/architecture.toml ──
    //
    // A4 (the audit findings tracker): these rules were gated on the
    // SCANNED repo carrying `.camerata/architecture.toml`, so `check()` returned
    // `Vec::new()` on every repo Camerata has ever audited. A brownfield client repo will never
    // carry that file — it is Camerata's own config format. Every test below returned ZERO
    // findings before the fix, because the whole function short-circuited on `Ok(None)`.

    /// req_a4: an UPWARD dependency (a repository importing a handler) is reported on a repo
    /// with NO authored config, from a layer map inferred from the repo's own layout.
    ///
    /// FAILS BEFORE THE FIX: `check()` began `let cfg = match architecture_config_from_files(..)
    /// { Ok(Some(cfg)) => cfg, _ => return Vec::new() }`, so this returned `[]`.
    #[test]
    fn req_a4_an_upward_edge_is_reported_with_no_architecture_toml() {
        let f = files(vec![
            (
                "src/repositories/orders_repo.rs",
                "use crate::controllers::orders::Ctx;\n\npub struct OrdersRepo;\n\n\
                 pub fn all(db: &Db) {\n    db.query(\"select id from orders limit 50\");\n}\n",
            ),
            ("src/controllers/orders.rs", "pub struct Ctx;\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        let hits: Vec<_> = vs
            .iter()
            .filter(|v| v.rule_id == RULE_NO_CROSS_BOUNDARY_IMPORTS)
            .collect();
        assert_eq!(hits.len(), 1, "{vs:#?}");
        assert_eq!(hits[0].file, "src/repositories/orders_repo.rs");
        // An inferred verdict is deliberately weaker than a config-confirmed one, and says so.
        assert_eq!(hits[0].severity, SEVERITY_MEDIUM, "{}", hits[0].message);
        assert!(hits[0].message.contains("INFERRED"), "{}", hits[0].message);
        assert!(hits[0].message.contains("UPWARD"), "{}", hits[0].message);
        // The evidence the inference rests on is named in the finding, not taken on trust.
        assert!(
            hits[0].message.contains("**/controllers/**"),
            "{}",
            hits[0].message
        );
    }

    /// An app with `in_layer` database calls in its repository, which imports from a controller,
    /// and `in_controller` calls in that controller.
    fn app_with_calls(in_layer: usize, in_controller: usize) -> Vec<(String, String)> {
        let calls = "db.task.count();\n";
        files(vec![
            (
                "src/repositories/tasks.ts",
                &format!(
                    "import type {{ Page }} from '../controllers/tasks';\n{}",
                    calls.repeat(in_layer)
                ),
            ),
            (
                "src/controllers/tasks.ts",
                &format!(
                    "export type Page = {{ limit: number }};\n{}",
                    calls.repeat(in_controller)
                ),
            ),
        ])
    }

    /// #1707, A2: a folder is a layer of the app when at least two thirds of the database calls go
    /// through it.
    #[test]
    fn an_inferred_layer_counts_from_two_thirds_of_the_database_calls() {
        let reported = |in_layer, in_controller| {
            let f = app_with_calls(in_layer, in_controller);
            ImportBoundaryChecker.check(&view(&f)).len()
        };
        assert_eq!(reported(3, 0), 1);
        assert_eq!(reported(2, 1), 1, "exactly two thirds");
        assert_eq!(reported(3, 2), 0, "three of five is less");
        assert_eq!(reported(1, 3), 0);
        assert_eq!(reported(0, 0), 0, "nothing to measure by");
    }

    /// The calls of a test do not count, and the message names the measure.
    #[test]
    fn database_calls_in_tests_are_left_out_of_the_measure() {
        let mut f = app_with_calls(2, 0);
        f.push(("src/repositories/tasks.test.ts".to_string(), String::new()));
        f.push((
            "tests/tasks.test.ts".to_string(),
            "db.task.count();\n".repeat(9),
        ));
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert!(
            vs[0].message.contains("2 of 2 database calls"),
            "{}",
            vs[0].message
        );
    }

    /// Work beside the running app does not count: a seed file often holds more calls than the
    /// app and would hide its layer.
    #[test]
    fn database_calls_in_seeds_scripts_and_migrations_are_left_out_of_the_measure() {
        let reported = |path: &str| {
            let mut f = app_with_calls(8, 0);
            f.push((path.to_string(), "db.task.create({});\n".repeat(12)));
            ImportBoundaryChecker.check(&view(&f)).len()
        };
        for path in [
            "prisma/seed.ts",
            "apps/web/prisma/demo.ts",
            "scripts/backfill.ts",
            "db/migrations/001.ts",
            "src/seeds/tasks.ts",
            "src/lib/seed.ts",
            "src/lib/tasks.seed.ts",
            "src/lib/seed-tasks.ts",
        ] {
            assert_eq!(reported(path), 1, "{path}");
        }
        for path in [
            "src/lib/tasks.ts",
            "src/lib/proceed.ts",
            "src/prisma/tasks.ts",
            "src/lib/scripts.ts",
        ] {
            assert_eq!(reported(path), 0, "{path} is a part of the app");
        }
    }

    /// A service that imports from a controller is measured by the calls in the services and
    /// below, the domain by the data layer.
    #[test]
    fn a_layer_above_the_data_layer_counts_the_calls_below_it() {
        let app = |file: &str| {
            files(vec![
                (file, "import { Page } from '../controllers/tasks';\n"),
                ("src/controllers/tasks.ts", "export class Page {}\n"),
                ("src/repositories/tasks.ts", "prisma.task.count();\n"),
            ])
        };
        for file in ["src/services/tasks.ts", "src/domain/tasks.ts"] {
            let f = app(file);
            assert_eq!(ImportBoundaryChecker.check(&view(&f)).len(), 1, "{file}");
        }
    }

    #[test]
    fn the_data_layer_rank_is_the_one_of_the_layer_list() {
        assert_eq!(inferred_layer_rank("repositories"), Some(DATA_LAYER_RANK));
    }

    #[test]
    fn a_database_call_is_told_by_a_whole_name() {
        let call = |receiver: &str, method: &str| {
            is_db_call(&extract::MethodCall {
                receiver: receiver.into(),
                method: method.into(),
                line: 1,
            })
        };
        assert!(call("db.task", "findMany"));
        assert!(call("this.prisma.task", "findMany"));
        assert!(call("self.pool", "acquire"));
        assert!(call("supabase", "from"));
        assert!(call("supabaseAdmin", "from"));
        assert!(call("self.session", "execute"));
        assert!(!call("supabase.auth", "getUser"));
        assert!(!call("session", "destroy"));
        assert!(!call("feedback", "from"));
        assert!(!call("dbConfig", "get"));
    }

    /// req_a4: the inferred map is PERMISSIVE downward. A handler importing a repository
    /// directly — flagged `high` under the authored `LAYERED_CONFIG`, which does not allow
    /// that edge — is NOT flagged under inference, because no inferred map can know whether
    /// this project intends to allow it. Guessing the allow-list would flood a brownfield repo
    /// with findings against a policy nobody authored.
    #[test]
    fn req_a4_a_downward_edge_is_not_reported_under_an_inferred_map() {
        let f = files(vec![
            (
                "src/controllers/orders.rs",
                "use crate::repositories::orders_repo::OrdersRepo;\n\npub fn f(_r: &OrdersRepo) {}\n",
            ),
            ("src/repositories/orders_repo.rs", "pub struct OrdersRepo;\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert!(
            vs.is_empty(),
            "an inferred map must not judge downward edges — only unambiguous upward ones: {vs:#?}"
        );
    }

    /// req_a4: a repo with no recognisable layering gets no inferred map and the checker
    /// abstains completely — requirement H1's "a rule that does not run because it is
    /// irrelevant to the scanned stack is CORRECT". Inference must never manufacture a verdict
    /// out of thin evidence.
    #[test]
    fn req_a4_a_flat_repo_with_no_layering_evidence_yields_nothing() {
        let f = files(vec![
            ("src/main.rs", "mod util;\nfn main() {}\n"),
            ("src/util.rs", "pub fn helper() {}\n"),
        ]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    /// req_a4: the two facets inference deliberately does NOT enable stay authored-config-only.
    /// `ARCH-API-DTOS-1` is opt-in by its own TOML (`default = false`) and
    /// `ARCH-STRICT-LAYERING-1` needs `[db].handles`, which could only be inferred by
    /// substring-matching a DB-client keyword list — the lexical-keyword-list shape the
    /// 2026-10-09 review explicitly banned.
    #[test]
    fn req_a4_dtos_and_strict_layering_facets_stay_authored_config_only() {
        let f = files(vec![
            (
                "src/controllers/orders.ts",
                "import { Order } from '../domain/order';\nimport { db } from 'prisma';\n\
                 export const h = () => db.query();\n",
            ),
            ("src/domain/order.ts", "export class Order {}\n"),
            ("src/services/order_service.ts", "export const s = 1;\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        for v in &vs {
            assert_ne!(v.rule_id, RULE_API_DTOS, "{v:#?}");
            assert_ne!(v.rule_id, RULE_STRICT_LAYERING, "{v:#?}");
        }
    }

    /// req_a4 (no regression): an AUTHORED config keeps today's behaviour exactly — full
    /// allow-list semantics and `high` severity, with no "INFERRED" caveat anywhere. The
    /// inference path must be strictly additive.
    #[test]
    fn req_a4_an_authored_config_keeps_high_severity_and_full_allow_list_semantics() {
        let f = with_config(vec![
            (
                "src/routes/orders.rs",
                "use crate::repositories::orders_repo::OrdersRepo;\n\npub fn f(_r: &OrdersRepo) {}\n",
            ),
            ("src/repositories/orders_repo.rs", "pub struct OrdersRepo;\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        let hits: Vec<_> = vs
            .iter()
            .filter(|v| v.rule_id == RULE_NO_CROSS_BOUNDARY_IMPORTS)
            .collect();
        assert_eq!(hits.len(), 1, "{vs:#?}");
        assert_eq!(hits[0].severity, SEVERITY_HIGH);
        assert!(!hits[0].message.contains("INFERRED"), "{}", hits[0].message);
    }

    /// req_a4: a MALFORMED authored config never falls through to inference. A broken map the
    /// operator wrote is a config error to surface, not an invitation to guess at one.
    #[test]
    fn req_a4_a_malformed_authored_config_never_falls_through_to_inference() {
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, "this is not valid toml ===\n"),
            (
                "src/repositories/orders_repo.rs",
                "use crate::controllers::orders::Ctx;\n\npub struct OrdersRepo;\n",
            ),
            ("src/controllers/orders.rs", "pub struct Ctx;\n"),
        ]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    // ── ARCH-NO-CROSS-BOUNDARY-IMPORTS-1: Rust fixture ─────────────────────────

    #[test]
    fn rust_handler_importing_repository_directly_is_flagged_with_file_line_and_layers() {
        let f = with_config(vec![
            (
                "src/routes/orders.rs",
                "use crate::repositories::orders_repo::OrdersRepo;\n\npub fn f(_r: &OrdersRepo) {}\n",
            ),
            ("src/repositories/orders_repo.rs", "pub struct OrdersRepo;\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        let hits: Vec<_> = vs
            .iter()
            .filter(|v| v.rule_id == RULE_NO_CROSS_BOUNDARY_IMPORTS)
            .collect();
        assert_eq!(hits.len(), 1, "{vs:#?}");
        assert_eq!(hits[0].file, "src/routes/orders.rs");
        assert_eq!(hits[0].line, 1);
        assert!(hits[0].message.contains("handlers"), "{}", hits[0].message);
        assert!(
            hits[0].message.contains("repositories"),
            "{}",
            hits[0].message
        );
        assert_eq!(hits[0].severity, SEVERITY_HIGH);
    }

    #[test]
    fn rust_compliant_layered_repo_is_clean() {
        let f = with_config(vec![
            (
                "src/services/order_service.rs",
                "use crate::repositories::orders_repo::OrdersRepo;\nuse crate::domain::order::Order;\n",
            ),
            (
                "src/repositories/orders_repo.rs",
                "use crate::domain::order::Order;\npub struct OrdersRepo;\n",
            ),
            ("src/domain/order.rs", "pub struct Order;\n"),
        ]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    // ── ARCH-NO-CROSS-BOUNDARY-IMPORTS-1: TS fixture (multi-language proof) ────

    #[test]
    fn ts_handler_importing_repository_directly_is_flagged() {
        let f = with_config(vec![
            (
                "src/routes/orders.ts",
                "import { OrdersRepo } from '../repositories/orders_repo';\nexport function f(r: OrdersRepo) {}\n",
            ),
            ("src/repositories/orders_repo.ts", "export class OrdersRepo {}\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        let hits: Vec<_> = vs
            .iter()
            .filter(|v| v.rule_id == RULE_NO_CROSS_BOUNDARY_IMPORTS)
            .collect();
        assert_eq!(hits.len(), 1, "{vs:#?}");
        assert_eq!(hits[0].file, "src/routes/orders.ts");
        assert_eq!(hits[0].line, 1);
    }

    #[test]
    fn ts_compliant_layered_repo_is_clean() {
        let f = with_config(vec![
            (
                "src/services/order_service.ts",
                "import { OrdersRepo } from '../repositories/orders_repo';\nimport { Order } from '../domain/order';\n",
            ),
            (
                "src/repositories/orders_repo.ts",
                "import { Order } from '../domain/order';\nexport class OrdersRepo {}\n",
            ),
            ("src/domain/order.ts", "export class Order {}\n"),
        ]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    // ── D3: no-config repo abstains entirely ───────────────────────────────────

    #[test]
    fn no_config_repo_emits_zero_deterministic_findings() {
        let f = files(vec![(
            "src/routes/orders.ts",
            "import { OrdersRepo } from '../repositories/orders_repo';\n",
        )]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn no_config_repo_stays_config_unsatisfied() {
        let f = files(vec![("src/routes/orders.ts", "")]);
        assert!(ImportBoundaryChecker.config_unsatisfied_for(&view(&f)));
    }

    #[test]
    fn no_config_repo_rule_ids_stay_in_llm_advisory_set_per_d3() {
        let f = files(vec![("README.md", "")]);
        let repo = view(&f);
        let per_repo = crate::arch_checker::checker_rule_ids_for_repo(&repo);
        for id in RULE_IDS {
            assert!(
                !per_repo.contains(id),
                "{id} must stay LLM-advisory without config: {per_repo:?}"
            );
        }
    }

    #[test]
    fn config_present_repo_rule_ids_are_excluded_from_llm_advisory_set() {
        let f = with_config(vec![]);
        assert!(!ImportBoundaryChecker.config_unsatisfied_for(&view(&f)));
        let repo = view(&f);
        let per_repo = crate::arch_checker::checker_rule_ids_for_repo(&repo);
        for id in RULE_IDS {
            assert!(
                per_repo.contains(id),
                "{id} must be excluded from the LLM prompt once configured: {per_repo:?}"
            );
        }
    }

    #[test]
    fn malformed_config_is_treated_like_absent_config_not_a_panic() {
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, "}{ not valid toml at all"),
            (
                "src/routes/orders.ts",
                "import { OrdersRepo } from '../repositories/orders_repo';\n",
            ),
        ]);
        let repo = view(&f);
        assert!(ImportBoundaryChecker.check(&repo).is_empty());
        assert!(ImportBoundaryChecker.config_unsatisfied_for(&repo));
    }

    // ── false-negative safeguards: unresolved / unclassified never false-flag ──

    #[test]
    fn external_package_import_produces_no_false_positive() {
        let f = with_config(vec![(
            "src/routes/orders.ts",
            "import React from 'react';\n",
        )]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn file_outside_every_declared_layer_produces_no_false_positive() {
        // "src/utils/misc.ts" matches no [layers] glob at all — its import is real and
        // resolves, but neither endpoint (nor the source) is a declared layer, so it must
        // never be judged.
        let f = with_config(vec![
            (
                "src/utils/misc.ts",
                "import { OrdersRepo } from '../repositories/orders_repo';\n",
            ),
            (
                "src/repositories/orders_repo.ts",
                "export class OrdersRepo {}\n",
            ),
        ]);
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn layer_conflict_from_overlapping_globs_is_dropped_not_flagged() {
        let conflicting_cfg = r#"
version = 1
[layers]
handlers = ["src/shared/**"]
services = ["src/shared/**"]
[imports]
handlers = []
services = []
"#;
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, conflicting_cfg),
            ("src/shared/orders.ts", "import { x } from './other';\n"),
            ("src/shared/other.ts", "export const x = 1;\n"),
        ]);
        // Both endpoints hit a LayerConflict (two layers match the same glob) — must be
        // dropped, never flagged, per the false-negative discipline.
        assert!(ImportBoundaryChecker.check(&view(&f)).is_empty());
    }

    // ── ARCH-API-DTOS-1 ─────────────────────────────────────────────────────────

    const DTOS_CONFIG: &str = r#"
version = 1
[layers]
controllers = ["src/controllers/**"]
domain      = ["src/domain/**"]
[imports]
controllers = ["domain"]
domain      = []
[dtos]
domain_types = ["src/domain/**"]
controllers  = ["src/controllers/**"]
"#;

    #[test]
    fn controller_importing_domain_type_directly_is_flagged_as_api_dtos() {
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, DTOS_CONFIG),
            (
                "src/controllers/orders.ts",
                "import { Order } from '../domain/order';\n",
            ),
            ("src/domain/order.ts", "export class Order {}\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        let hits: Vec<_> = vs.iter().filter(|v| v.rule_id == RULE_API_DTOS).collect();
        assert_eq!(hits.len(), 1, "{vs:#?}");
        assert_eq!(hits[0].file, "src/controllers/orders.ts");
    }

    #[test]
    fn api_dtos_facet_is_silent_when_dtos_section_absent() {
        // [layers]/[imports] present (so cross-boundary CAN fire), but no [dtos] section —
        // ARCH-API-DTOS-1 must emit nothing (the default=false, opt-in rule).
        let f = with_config(vec![
            (
                "src/services/order_service.ts",
                "import { OrdersRepo } from '../repositories/orders_repo';\n",
            ),
            (
                "src/repositories/orders_repo.ts",
                "export class OrdersRepo {}\n",
            ),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert!(vs.iter().all(|v| v.rule_id != RULE_API_DTOS), "{vs:#?}");
    }

    // ── ARCH-STRICT-LAYERING-1 (import facet) ───────────────────────────────────

    const DB_CONFIG: &str = r#"
version = 1
[layers]
handlers     = ["src/routes/**"]
services     = ["src/services/**"]
repositories = ["src/repositories/**"]
[imports]
handlers     = ["services"]
services     = ["repositories"]
repositories = []
[db]
handles = ["prisma", "supabase", "sea_orm"]
allowed_in = ["repositories"]
tx_flow_control_in = ["services"]
"#;

    #[test]
    fn handler_importing_db_client_package_outside_allowed_layers_is_flagged() {
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, DB_CONFIG),
            (
                "src/routes/orders.ts",
                "import { PrismaClient } from '@prisma/client';\n",
            ),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        let hits: Vec<_> = vs
            .iter()
            .filter(|v| v.rule_id == RULE_STRICT_LAYERING)
            .collect();
        assert_eq!(hits.len(), 1, "{vs:#?}");
        assert_eq!(hits[0].file, "src/routes/orders.ts");
        assert!(hits[0].message.contains("prisma"), "{}", hits[0].message);
    }

    #[test]
    fn repository_importing_db_client_package_in_allowed_in_is_clean() {
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, DB_CONFIG),
            (
                "src/repositories/orders_repo.ts",
                "import { PrismaClient } from '@prisma/client';\n",
            ),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert!(
            vs.iter().all(|v| v.rule_id != RULE_STRICT_LAYERING),
            "{vs:#?}"
        );
    }

    #[test]
    fn service_importing_db_client_for_tx_flow_control_is_exempted() {
        // [db].tx_flow_control_in = ["services"] — a service importing the DB client to wrap
        // a repository call in a transaction is the rule's own documented exception; this
        // checker's import facet must not flag it (see the module doc's exemption note).
        let f = files(vec![
            (ARCHITECTURE_CONFIG_PATH, DB_CONFIG),
            (
                "src/services/order_service.ts",
                "import { PrismaClient } from '@prisma/client';\n",
            ),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert!(
            vs.iter().all(|v| v.rule_id != RULE_STRICT_LAYERING),
            "{vs:#?}"
        );
    }

    #[test]
    fn strict_layering_facet_is_silent_when_db_section_absent() {
        let f = with_config(vec![(
            "src/routes/orders.ts",
            "import { PrismaClient } from '@prisma/client';\n",
        )]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert!(
            vs.iter().all(|v| v.rule_id != RULE_STRICT_LAYERING),
            "{vs:#?}"
        );
    }

    #[test]
    fn db_marker_token_match_does_not_substring_match_an_unrelated_specifier() {
        // "db" as a marker must NOT match a specifier like "database-types" via substring —
        // only an exact token match counts.
        let f =
            files(vec![
            (
                ARCHITECTURE_CONFIG_PATH,
                "version = 1\n[layers]\nhandlers = [\"src/routes/**\"]\n[imports]\nhandlers = []\n\
                 [db]\nhandles = [\"db\"]\nallowed_in = []\n",
            ),
            ("src/routes/orders.ts", "import { Types } from 'database-types';\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert!(
            vs.iter().all(|v| v.rule_id != RULE_STRICT_LAYERING),
            "{vs:#?}"
        );
    }

    // ── adversarial: malformed source does not panic ───────────────────────────

    #[test]
    fn malformed_source_files_do_not_panic() {
        let f = with_config(vec![
            ("src/routes/broken.rs", "fn {{{ not valid rust at all"),
            ("src/routes/broken.ts", "import { from 'oops"),
            ("src/routes/broken.py", "def f(:\n    pass"),
        ]);
        // Must not panic; the extractors degrade to fewer/zero results on garbage input.
        let _ = ImportBoundaryChecker.check(&view(&f));
    }

    #[test]
    fn empty_file_set_does_not_panic() {
        let empty: Vec<(String, String)> = Vec::new();
        assert!(ImportBoundaryChecker.check(&view(&empty)).is_empty());
    }

    // ── registry wiring ──────────────────────────────────────────────────────────

    #[test]
    fn checker_is_registered_and_answers_its_three_rule_ids() {
        let ids: HashSet<&str> = crate::arch_checker::all_checkers()
            .iter()
            .flat_map(|c| c.rule_ids().iter().copied())
            .collect();
        for id in RULE_IDS {
            assert!(ids.contains(id), "{id} missing from the registry: {ids:?}");
        }
    }

    #[test]
    fn checker_interest_globs_scope_out_unrelated_files() {
        let f = files(vec![("README.md", "")]);
        assert!(!crate::arch_checker::checker_applies(
            &ImportBoundaryChecker,
            &f
        ));
    }
}
