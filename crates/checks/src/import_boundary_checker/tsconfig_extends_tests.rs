//! #1066: the boundary finding through a `tsconfig.json` `extends` chain. The checks' import
//! graph follows `extends` as `tsc` does, so an alias a package config inherits from a base
//! config (commented or plain) still gives the finding, and a commented package config that
//! now parses never hides the alias its base sets.

use super::*;
use crate::arch_checker::matches_any_glob;

const PACKAGE_LAYERS: &str = r#"
version = 1

[layers]
handlers     = ["packages/web/src/routes/**"]
services     = ["packages/web/src/services/**"]
repositories = ["packages/web/src/repositories/**"]
domain       = ["packages/web/src/domain/**"]

[imports]
handlers     = ["services", "domain"]
services     = ["repositories", "domain"]
repositories = ["domain"]
domain       = []
"#;

/// A package whose handler reaches a repository through the `@/` alias, with the given configs.
fn package_repo(configs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut pairs: Vec<(&str, &str)> = configs.to_vec();
    pairs.push((ARCHITECTURE_CONFIG_PATH, PACKAGE_LAYERS));
    pairs.push((
        "packages/web/src/routes/orders.ts",
        "import { OrdersRepo } from '@/repositories/orders_repo';\nexport function f(r: OrdersRepo) {}\n",
    ));
    pairs.push((
        "packages/web/src/repositories/orders_repo.ts",
        "export class OrdersRepo {}\n",
    ));
    pairs
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// The boundary findings on the handler.
fn boundary_hits(files: &[(String, String)]) -> Vec<ArchViolation> {
    let repo = RepoView {
        spec: "test/repo",
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    ImportBoundaryChecker
        .check(&repo)
        .into_iter()
        .filter(|v| v.rule_id == RULE_NO_CROSS_BOUNDARY_IMPORTS)
        .collect()
}

/// The layout the review named: a plain root config sets the alias, and the package config
/// (with a comment, as `tsc --init` writes) only extends it. Before #1066 the package config was
/// skipped, so the root governed and the finding fired; it must still fire now that the package
/// config parses and is the nearest.
#[test]
fn a_commented_package_config_does_not_hide_the_alias_its_root_base_sets() {
    let f = package_repo(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["packages/web/src/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            "{\n  // the web package\n  \"extends\": \"../../tsconfig.json\",\n  \
             \"compilerOptions\": {\"strict\": true,},\n}\n",
        ),
    ]);
    let hits = boundary_hits(&f);
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(hits[0].file, "packages/web/src/routes/orders.ts");
}

/// The issue's own case: a commented BASE config, reached only through `extends`, sets the
/// alias; the package config is plain.
#[test]
fn an_alias_from_a_commented_base_config_reached_through_extends_gives_the_boundary_finding() {
    let f = package_repo(&[
        (
            "tsconfig.base.json",
            "{\n  // shared by every package\n  \"compilerOptions\": {\n    /* aliases */\n    \
             \"baseUrl\": \"packages/web/src\",\n    \"paths\": {\"@/*\": [\"*\",]},\n  },\n}\n",
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json"}"#,
        ),
    ]);
    let hits = boundary_hits(&f);
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(hits[0].file, "packages/web/src/routes/orders.ts");
}

/// The twin: the same chain with a plain base config gives the same finding.
#[test]
fn an_alias_from_a_plain_base_config_reached_through_extends_gives_the_boundary_finding() {
    let f = package_repo(&[
        (
            "tsconfig.base.json",
            r#"{"compilerOptions": {"baseUrl": "packages/web/src", "paths": {"@/*": ["*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json"}"#,
        ),
    ]);
    assert_eq!(boundary_hits(&f).len(), 1);
}

/// A package config with its own alias and an `extends` the inspection cannot read (a registry
/// package) is read as before: its own alias still gives the finding.
#[test]
fn a_package_alias_beside_a_registry_extends_still_gives_the_boundary_finding() {
    let f = package_repo(&[(
        "packages/web/tsconfig.json",
        r#"{"extends": "@tsconfig/node20/tsconfig.json", "compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
    )]);
    assert_eq!(boundary_hits(&f).len(), 1);
}

/// The Layer-2 gate reads only the files the checker's interest globs match
/// (`collect_interest_files`), so a base config named as `tsc` projects name one
/// (`tsconfig.base.json`, `configs/tsconfig.app.json`) must match them too, or its alias never
/// reaches the graph there.
#[test]
fn the_layer_2_gate_reads_the_base_config_an_extends_names() {
    for (base_path, extends) in [
        ("tsconfig.base.json", "../../tsconfig.base.json"),
        (
            "configs/tsconfig.app.json",
            "../../configs/tsconfig.app.json",
        ),
    ] {
        let package_config = format!("{{\"extends\": \"{extends}\"}}");
        let all = package_repo(&[
            (
                base_path,
                "{\n  // shared\n  \"compilerOptions\": {\"paths\": {\"@/*\": \
                 [\"../packages/web/src/*\", \"packages/web/src/*\",]},},\n}\n",
            ),
            ("packages/web/tsconfig.json", &package_config),
        ]);
        let read: Vec<(String, String)> = all
            .into_iter()
            .filter(|(p, _)| matches_any_glob(ImportBoundaryChecker.interest_globs(), p))
            .collect();
        assert!(
            read.iter().any(|(p, _)| p == base_path),
            "{base_path} is not read by the Layer-2 gate"
        );
        assert_eq!(boundary_hits(&read).len(), 1, "{base_path}");
    }
}
