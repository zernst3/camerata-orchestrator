//! `ImportBoundaryChecker`: the first config-gated checker on the AST-extractor layer
//! (`docs/design/2026-07-27_ast-extractor-layer.md` §4 Group C). Builds the intra-repo import
//! graph ONCE ([`crate::extract::resolver::build_import_graph`]) and answers two rule ids over it
//! plus the `.camerata/architecture.toml` boundary map:
//!
//! - `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`: an import edge whose target layer is not in the source
//!   layer's `[imports]` allow-list.
//! - `ARCH-STRICT-LAYERING-1` (IMPORT FACET ONLY): a file in a declared layer importing a
//!   DB-client package (a `[db].handles` token match) outside `[db].allowed_in`. The fault of the
//!   rule is a CALL past the layer, which `strict_layering_call_checker` reports; an import only
//!   says that one is possible (the file may open a transaction or hand the client on), so it is
//!   held for a person.
//!
//! `ARCH-API-DTOS-1` is not answered here: its text calls a handler that imports the app's own
//! types correct in every option.
//!
//! # Only what the project declares
//!
//! The rule applies "only where the repository itself says which modules may import which", and
//! calls every import correct in a repo that says nothing, however its folders are named. So
//! without `.camerata/architecture.toml` (or with one that does not parse) this checker stays
//! silent, and both rule ids stay with the reviewer that reads the code
//! ([`ArchChecker::config_unsatisfied_for`]). A layer that `[imports]` does not mention while it
//! mentions others is an unclear statement, so its edges are held and not accused.
//!
//! Three kinds of import are never judged: one inside a single layer (it crosses no boundary),
//! one in a test and one in the file that puts the app together, unless the map names that file.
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
//! widening beyond the design table's literal wording.
//!
//! # False-negative discipline
//!
//! Every lookup that can be ambiguous ([`ArchitectureConfig::layer_for_path`]'s
//! `Err(LayerConflict)`, an unresolved import, a file matching no declared layer) is DROPPED,
//! never flagged — the same contract `resolver` and `layer_for_path` already carry, extended
//! here rather than re-litigated.

use std::collections::HashSet;

use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH, SEVERITY_MEDIUM,
};
use crate::architecture_config::{
    architecture_config_from_files, ArchitectureConfig, DbConfig, ARCHITECTURE_CONFIG_PATH,
};
use crate::database_calls::is_outside_the_layers;
use crate::extract;
use crate::extract::paths::is_test_path;
use crate::extract::resolver::{self, ResolvedImport};

pub const RULE_NO_CROSS_BOUNDARY_IMPORTS: &str = "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1";
pub const RULE_STRICT_LAYERING: &str = "ARCH-STRICT-LAYERING-1";

const RULE_IDS: &[&str] = &[RULE_NO_CROSS_BOUNDARY_IMPORTS, RULE_STRICT_LAYERING];

/// The source files the v1 extractor layer supports, plus the config files this checker
/// needs to READ from disk on the Layer-2 path (`NativeArchCheckRunner::collect_interest_files`
/// only reads files matching the union of every ARMED checker's `interest_globs` — so the
/// architecture.toml and any tsconfig.json path aliasing the resolver needs must be declared
/// here too, or the Layer-2 gate would silently see this checker as "unconfigured" even when
/// a real config sits on disk). `tsconfig*.json` also covers the base configs a `tsconfig.json`
/// extends under the names `tsc` projects give them (`tsconfig.base.json`,
/// `tsconfig.app.json`), whose aliases the graph inherits (#1066); a base under another name is
/// not read on that path, and its chain resolves through the config's own options only.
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
    "**/tsconfig*.json",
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
        let Ok(Some(cfg)) = architecture_config_from_files(repo.files) else {
            return Vec::new();
        };

        let mut out = Vec::new();
        for edge in &resolver::build_import_graph(repo.files) {
            check_cross_boundary(&cfg, edge, &mut out);
        }
        check_strict_layering_import_facet(&cfg, repo.files, &mut out);
        out
    }

    /// D3: gate on config PRESENCE (parses + exists) only.
    fn config_unsatisfied_for(&self, repo: &RepoView<'_>) -> bool {
        architecture_config_from_files(repo.files)
            .ok()
            .flatten()
            .is_none()
    }
}

/// `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`: `edge`'s source and target must classify into two
/// DIFFERENT declared layers (an unclassified endpoint, or a
/// [`crate::architecture_config::LayerConflict`] on either side, is dropped — never judged), and
/// the target layer must be in the source layer's `[imports]` allow-list.
fn check_cross_boundary(
    cfg: &ArchitectureConfig,
    edge: &ResolvedImport,
    out: &mut Vec<ArchViolation>,
) {
    let (Ok(Some(from_layer)), Ok(Some(to_layer))) = (
        cfg.layer_for_path(&edge.from_file),
        cfg.layer_for_path(&edge.to_file),
    ) else {
        return;
    };
    let is_unnamed_test_or_root = (is_test_path(&edge.from_file)
        || puts_the_app_together(&edge.from_file))
        && !names_this_kind_of_file(&cfg.layers[from_layer], &edge.from_file);
    if from_layer == to_layer || cfg.imports.is_empty() || is_unnamed_test_or_root {
        return;
    }
    let mut violation = ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_NO_CROSS_BOUNDARY_IMPORTS.to_string(),
        file: edge.from_file.clone(),
        line: edge.line,
        object: Some(edge.specifier.clone()),
        severity: SEVERITY_HIGH,
        message: String::new(),
    };
    let edge_text = format!(
        "\"{}\" (layer \"{from_layer}\") imports \"{}\" (layer \"{to_layer}\") via `{}`",
        edge.from_file, edge.to_file, edge.specifier
    );
    match cfg.imports.get(from_layer) {
        Some(allowed) if allowed.iter().any(|l| l.as_str() == to_layer) => return,
        Some(allowed) => {
            let allowed = if allowed.is_empty() {
                "(nothing)".to_string()
            } else {
                allowed.join(", ")
            };
            violation.message = format!(
                "{edge_text}, which this repo's own import rules forbid: by \
                 `{ARCHITECTURE_CONFIG_PATH}`, \"{from_layer}\" may import: {allowed} \
                 (ARCH-NO-CROSS-BOUNDARY-IMPORTS-1)"
            );
        }
        None => {
            violation.grade = ViolationGrade::Review;
            violation.severity = SEVERITY_MEDIUM;
            violation.message = format!(
                "{edge_text}. `{ARCHITECTURE_CONFIG_PATH}` says what other layers may import and \
                 has no entry for \"{from_layer}\", so it is unclear whether this import is \
                 allowed (ARCH-NO-CROSS-BOUNDARY-IMPORTS-1)"
            );
        }
    }
    out.push(violation);
}

/// Whether `path` is the file that puts the app together: `main`, `app`, `server` or `bootstrap`
/// at the top of a source tree.
fn puts_the_app_together(path: &str) -> bool {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = file.split('.').next().unwrap_or(file);
    matches!(stem, "main" | "app" | "server" | "bootstrap")
        && matches!(folder.rsplit('/').next(), Some("" | "src" | "app"))
}

/// Whether one of the layer's globs names `path` itself or tests, and not only the folder it
/// happens to sit in.
fn names_this_kind_of_file(globs: &[String], path: &str) -> bool {
    globs
        .iter()
        .any(|glob| glob == path || (is_test_path(path) && is_test_path(&glob.replace('*', "x"))))
}

/// `ARCH-STRICT-LAYERING-1` (import facet only): a raw (unresolved) per-file import scan for a
/// `[db].handles` marker — a real DB-client package is typically EXTERNAL (an npm package, a
/// crate), so this deliberately does NOT go through the resolved intra-repo graph the other
/// facet uses. A file whose declared layer is in `[db].allowed_in` OR
/// `[db].tx_flow_control_in` (see the module doc's exemption note) is skipped, and so are type
/// imports, tests, scripts and browser code. One held row per file.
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
        if exempt.contains(layer) || is_outside_the_layers(path, content) {
            continue;
        }
        let Some(lang) = extract::lang_for_path(path) else {
            continue;
        };
        let found = extract::imports(lang, content)
            .into_iter()
            .filter(|imp| !imp.type_only)
            .find_map(|imp| Some((matching_db_marker(&imp.specifier, &markers)?, imp)));
        if let Some((marker, imp)) = found {
            out.push(ArchViolation {
                grade: ViolationGrade::Review,
                rule_id: RULE_STRICT_LAYERING.to_string(),
                file: path.clone(),
                line: imp.line,
                object: Some(imp.specifier.clone()),
                severity: SEVERITY_MEDIUM,
                message: format!(
                    "\"{path}\" (layer \"{layer}\") imports `{}`, a database client (it matches \
                     [db].handles marker \"{marker}\"), and `{ARCHITECTURE_CONFIG_PATH}` allows \
                     direct database calls only in: {}. The import alone is no fault: it is correct \
                     when the file only opens a transaction, hands the client on or uses it for \
                     sign-in or storage. Check whether it reads or writes tables past the layer \
                     (ARCH-STRICT-LAYERING-1)",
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

#[cfg(test)]
mod correct_code_tests;
#[cfg(test)]
mod tsconfig_extends_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
        RepoView {
            spec: "test/repo",
            files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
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

    /// #1066: a commented `tsconfig.json` (`tsc --init` writes comments) still carries its
    /// aliases to the graph, so a handler reaching a repository through the alias is flagged.
    #[test]
    fn ts_alias_in_a_commented_tsconfig_still_gives_the_boundary_finding() {
        let f = with_config(vec![
            (
                "tsconfig.json",
                "{\n  // aliases\n  \"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": \
                 [\"src/*\",]}},\n}\n",
            ),
            (
                "src/routes/orders.ts",
                "import { OrdersRepo } from '@/repositories/orders_repo';\nexport function f(r: OrdersRepo) {}\n",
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
    }

    /// The twin: the same repo with a plain tsconfig gives the same finding.
    #[test]
    fn ts_alias_in_a_plain_tsconfig_gives_the_boundary_finding() {
        let f = with_config(vec![
            (
                "tsconfig.json",
                r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
            ),
            (
                "src/routes/orders.ts",
                "import { OrdersRepo } from '@/repositories/orders_repo';\nexport function f(r: OrdersRepo) {}\n",
            ),
            ("src/repositories/orders_repo.ts", "export class OrdersRepo {}\n"),
        ]);
        let vs = ImportBoundaryChecker.check(&view(&f));
        assert_eq!(
            vs.iter()
                .filter(|v| v.rule_id == RULE_NO_CROSS_BOUNDARY_IMPORTS)
                .count(),
            1,
            "{vs:#?}"
        );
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
    fn handler_importing_db_client_package_outside_allowed_layers_is_held() {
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
        assert_eq!(hits[0].grade, ViolationGrade::Review);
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
    fn checker_is_registered_and_answers_its_rule_ids() {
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
