//! #1066: the import graph the checks share follows a `tsconfig.json` `extends` chain as `tsc`
//! reads it, so an importer's nearest config resolves the alias it inherits. A chain the
//! inspection cannot read resolves through the config's own options only, as the graph always
//! did; nothing is guessed from it.

use super::*;

fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

const IMPORTER: &str = "packages/web/src/routes/orders.ts";

/// The files the graph links `IMPORTER` to (it imports `@/repositories/orders`), with the given
/// configs and both `packages/web/src/repositories/orders.ts` and `shared/repositories/orders.ts`
/// present, so a test can tell which alias won.
fn targets_with(configs: &[(&str, &str)]) -> Vec<String> {
    let mut pairs: Vec<(&str, &str)> = configs.to_vec();
    pairs.push((IMPORTER, "import { repo } from '@/repositories/orders';\n"));
    pairs.push((
        "packages/web/src/repositories/orders.ts",
        "export const repo = {};\n",
    ));
    pairs.push(("shared/repositories/orders.ts", "export const repo = {};\n"));
    let f = files(&pairs);
    let graph: Vec<String> = build_import_graph(&f)
        .into_iter()
        .filter(|e| e.from_file == IMPORTER)
        .map(|e| e.to_file)
        .collect();
    // The single-specifier resolver the checkers share agrees with the graph.
    let resolver = EcmaResolver::new(&f);
    let one: Vec<String> = resolver
        .resolve(IMPORTER, "@/repositories/orders")
        .into_iter()
        .collect();
    assert_eq!(graph, one, "the graph and EcmaResolver disagree");
    graph
}

fn web() -> Vec<String> {
    vec!["packages/web/src/repositories/orders.ts".to_string()]
}

#[test]
fn an_alias_inherited_from_a_root_config_is_followed() {
    let targets = targets_with(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["packages/web/src/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            "{\n  // web\n  \"extends\": \"../../tsconfig.json\",\n}\n",
        ),
    ]);
    assert_eq!(targets, web());
}

#[test]
fn paths_without_a_base_url_are_relative_to_the_config_that_sets_them() {
    let targets = targets_with(&[
        (
            "configs/tsconfig.base.json",
            r#"{"compilerOptions": {"paths": {"@/*": ["../packages/web/src/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../configs/tsconfig.base"}"#,
        ),
    ]);
    assert_eq!(targets, web());
}

#[test]
fn the_package_configs_own_paths_replace_the_inherited_ones() {
    let targets = targets_with(&[
        (
            "tsconfig.base.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["shared/*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json", "compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
        ),
    ]);
    assert_eq!(targets, web());
}

#[test]
fn a_later_extends_entry_wins_over_an_earlier_one() {
    let targets = targets_with(&[
        (
            "shared.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["shared/*"]}}}"#,
        ),
        (
            "web.json",
            r#"{"compilerOptions": {"baseUrl": "packages/web/src", "paths": {"@/*": ["*"]}}}"#,
        ),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": ["../../shared.json", "../../web.json"]}"#,
        ),
    ]);
    assert_eq!(targets, web());
}

#[test]
fn a_chain_with_a_base_that_does_not_parse_resolves_through_the_own_options_only() {
    // The broken base might set anything, so nothing is inherited from the chain; the
    // package's own alias still resolves, as it did before the graph followed `extends`.
    let own = targets_with(&[
        ("tsconfig.base.json", "{ not json !!"),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json", "compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
        ),
    ]);
    assert_eq!(own, web());
    // With no alias of its own, nothing resolves: never a guess.
    let none = targets_with(&[
        ("tsconfig.base.json", "{ not json !!"),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../tsconfig.base.json"}"#,
        ),
    ]);
    assert!(none.is_empty(), "{none:?}");
}

#[test]
fn an_extends_cycle_resolves_through_the_own_options_only() {
    let targets = targets_with(&[
        (
            "a.json",
            r#"{"extends": "./b.json", "compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["shared/*"]}}}"#,
        ),
        ("b.json", r#"{"extends": "./a.json"}"#),
        (
            "packages/web/tsconfig.json",
            r#"{"extends": "../../a.json"}"#,
        ),
    ]);
    assert!(targets.is_empty(), "{targets:?}");
}
