use super::*;

fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn run(f: &[(String, String)]) -> Vec<ArchViolation> {
    OneImportPathChecker.check(&RepoView {
        spec: "test/repo",
        files: f,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// A barrel `lib/index.ts` over the origin `lib/x.ts`, with the given re-export line.
fn lib_with(reexport: &str, extra: Vec<(&str, &str)>) -> Vec<(String, String)> {
    let mut v = vec![
        ("lib/x.ts", "export function a() {}\n"),
        ("lib/index.ts", reexport),
    ];
    v.extend(extra);
    files(v)
}

// ── positives ──────────────────────────────────────────────────────────────

/// Owner ruling 2026-10-21 (docs/decisions/2026-10-28_consistency_rules_scope.md): a split
/// between the origin file and an INDEX barrel is a violation, not an exemption.
#[test]
fn symbol_imported_from_origin_and_from_barrel_is_flagged() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib/x';\n"),
        ],
    );
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    let v = &vs[0];
    assert_eq!(v.rule_id, RULE_ONE_IMPORT_PATH);
    assert_eq!(v.file, "lib/index.ts");
    assert_eq!(v.line, 1);
    assert_eq!(v.severity, SEVERITY_MEDIUM);
    assert_eq!(v.object.as_deref(), Some("a"));
    for needle in [
        "`a`",
        "lib/x.ts",
        "lib/index.ts",
        "app/one.ts",
        "app/two.ts",
    ] {
        assert!(
            v.message.contains(needle),
            "{needle} missing: {}",
            v.message
        );
    }
    assert!(v.message.contains("Pick one home"), "{}", v.message);
}

#[test]
fn aliased_re_export_is_followed_to_the_origin_name() {
    let f = lib_with(
        "// barrel\nexport { a as b } from './x';\n",
        vec![
            ("app/one.ts", "import { b } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib/x';\n"),
        ],
    );
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].file, "lib/index.ts");
    assert_eq!(vs[0].line, 2);
}

#[test]
fn star_re_export_is_followed_to_the_origin() {
    let f = lib_with(
        "export * from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib/x';\n"),
        ],
    );
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].file, "lib/index.ts");
}

#[test]
fn default_export_re_exported_by_name_is_flagged() {
    let f = files(vec![
        ("lib/x.ts", "export default function widget() {}\n"),
        ("lib/index.ts", "export { default as Widget } from './x';\n"),
        ("app/one.ts", "import { Widget } from '../lib';\n"),
        ("app/two.ts", "import Widget from '../lib/x';\n"),
    ]);
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].object.as_deref(), Some("default"));
    assert!(
        vs[0].message.contains("default export"),
        "{}",
        vs[0].message
    );
}

#[test]
fn a_barrel_of_barrels_is_followed_and_every_path_is_listed() {
    let f = files(vec![
        ("pkg/lib/x.ts", "export const a = 1;\n"),
        ("pkg/lib/index.ts", "export { a } from './x';\n"),
        ("pkg/index.ts", "export * from './lib';\n"),
        ("app/one.ts", "import { a } from '../pkg';\n"),
        ("app/two.ts", "import { a } from '../pkg/lib';\n"),
        ("app/three.ts", "import { a } from '../pkg/lib/x';\n"),
    ]);
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    for needle in ["pkg/index.ts", "pkg/lib/index.ts", "pkg/lib/x.ts"] {
        assert!(
            vs[0].message.contains(needle),
            "{needle}: {}",
            vs[0].message
        );
    }
}

#[test]
fn two_different_barrels_over_one_origin_are_flagged() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("one/index.ts", "export { a } from '../lib/x';\n"),
        ("two/index.ts", "export { a } from '../lib/x';\n"),
        ("app/p.ts", "import { a } from '../one';\n"),
        ("app/q.ts", "import { a } from '../two';\n"),
    ]);
    assert_eq!(run(&f).len(), 1);
}

#[test]
fn js_jsx_and_mjs_files_are_covered() {
    let f = files(vec![
        ("lib/x.js", "export function a() {}\n"),
        ("lib/index.js", "export { a } from './x.js';\n"),
        ("app/one.jsx", "import { a } from '../lib';\n"),
        ("app/two.mjs", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(run(&f).len(), 1);
}

#[test]
fn aliased_and_unaliased_names_of_one_origin_group_together() {
    // M exports the symbol as `b`; a second barrel exports it as `a`.
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("m/index.ts", "export { a as b } from '../lib/x';\n"),
        ("app/one.ts", "import { b } from '../m';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(run(&f).len(), 1);
}

#[test]
fn two_split_symbols_yield_one_violation_each() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\nexport const b = 2;\n"),
        ("lib/index.ts", "export { a, b } from './x';\n"),
        (
            "app/one.ts",
            "import { a } from '../lib';\nimport { b } from '../lib';\n",
        ),
        (
            "app/two.ts",
            "import { a } from '../lib/x';\nimport { b } from '../lib/x';\n",
        ),
    ]);
    let vs = run(&f);
    assert_eq!(vs.len(), 2, "{vs:#?}");
    let names: BTreeSet<_> = vs.iter().filter_map(|v| v.object.clone()).collect();
    assert_eq!(names, BTreeSet::from(["a".to_string(), "b".to_string()]));
}

#[test]
fn importer_list_is_capped_and_says_how_many_more() {
    let mut v = vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/index.ts", "export { a } from './x';\n"),
        ("app/direct.ts", "import { a } from '../lib/x';\n"),
    ];
    let names: Vec<String> = (0..5).map(|i| format!("app/via{i}.ts")).collect();
    for n in &names {
        v.push((n.as_str(), "import { a } from '../lib';\n"));
    }
    let vs = run(&files(v));
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(vs[0].message.contains("and 2 more"), "{}", vs[0].message);
    assert!(!vs[0].message.contains("app/via4.ts"), "{}", vs[0].message);
}

#[test]
fn message_is_client_voice_without_dashes_or_tool_names() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib/x';\n"),
        ],
    );
    let m = &run(&f)[0].message;
    assert!(!m.contains('\u{2014}') && !m.contains('\u{2013}'), "{m}");
    for banned in ["camerata", "Camerata", "eslint", "ESLint", "Semgrep"] {
        assert!(!m.contains(banned), "{banned} in {m}");
    }
}

// ── safe twins ─────────────────────────────────────────────────────────────

#[test]
fn safe_twin_every_outside_importer_uses_the_one_barrel() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib/index';\n"),
            ("other/three.ts", "import { a } from '../lib';\n"),
        ],
    );
    assert!(run(&f).is_empty());
}

#[test]
fn safe_twin_barrel_internal_sibling_imports_plus_outside_barrel_users() {
    let f = lib_with(
        "export { a } from './x';\nexport { y } from './y';\n",
        vec![
            (
                "lib/y.ts",
                "import { a } from './x';\nexport const y = a;\n",
            ),
            ("lib/deep/z.ts", "import { a } from '../x';\n"),
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib';\n"),
        ],
    );
    assert!(run(&f).is_empty());
}

#[test]
fn safe_twin_relative_position_spelling_of_the_same_file() {
    // `./utils` from a/ and `../a/utils` from b/ are one file. A barrel exists but nobody
    // imports through it, so there is exactly one resolved target.
    let f = files(vec![
        ("a/utils.ts", "export const u = 1;\n"),
        ("a/consumer.ts", "import { u } from './utils';\n"),
        ("b/consumer.ts", "import { u } from '../a/utils';\n"),
        ("shared/index.ts", "export { u } from '../a/utils';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn safe_twin_tsconfig_alias_versus_relative_path_to_the_same_file() {
    let f = files(vec![
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
        ),
        ("src/lib/x.ts", "export const a = 1;\n"),
        ("src/lib/index.ts", "export { a } from './x';\n"),
        ("src/app/one.ts", "import { a } from '@/lib/x';\n"),
        ("src/app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn tsconfig_alias_to_a_barrel_still_counts_as_the_barrel_path() {
    let f = files(vec![
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
        ),
        ("src/lib/x.ts", "export const a = 1;\n"),
        ("src/lib/index.ts", "export { a } from './x';\n"),
        ("src/app/one.ts", "import { a } from '@/lib';\n"),
        ("src/app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(run(&f).len(), 1);
}

#[test]
fn safe_twin_same_name_different_origin_files() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/index.ts", "export { a } from './x';\n"),
        ("other/z.ts", "export const a = 2;\n"),
        ("app/one.ts", "import { a } from '../lib';\n"),
        ("app/two.ts", "import { a } from '../other/z';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn safe_twin_test_files_importing_deep_are_excluded() {
    for test_path in [
        "app/one.test.ts",
        "app/one.spec.tsx",
        "app/__tests__/one.ts",
        "tests/one.ts",
        "test/one.ts",
        "app/tests/helpers/one.ts",
    ] {
        let f = lib_with(
            "export { a } from './x';\n",
            vec![
                ("app/real.ts", "import { a } from '../lib';\n"),
                (test_path, "import { a } from '../lib/x';\n"),
            ],
        );
        assert!(run(&f).is_empty(), "{test_path} must be excluded");
    }
}

#[test]
fn a_non_test_path_with_test_in_a_longer_name_is_still_counted() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/real.ts", "import { a } from '../lib';\n"),
            ("app/contest/two.ts", "import { a } from '../../lib/x';\n"),
        ],
    );
    assert_eq!(run(&f).len(), 1);
}

#[test]
fn aliased_re_export_trap_own_a_and_aliased_b_are_different_symbols() {
    // M has its OWN `a` and also `export { a as b } from './x'`. Importers of `a` from M
    // and of `a` from x are different symbols and must not be grouped.
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        (
            "lib/m.ts",
            "export const a = 99;\nexport { a as b } from './x';\n",
        ),
        ("app/one.ts", "import { a } from '../lib/m';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
    // ...while `b` from M really is x's `a`, so b-from-M plus a-from-x IS a split.
    let g = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        (
            "m/m.ts",
            "export const a = 99;\nexport { a as b } from '../lib/x';\n",
        ),
        ("app/one.ts", "import { b } from '../m/m';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(run(&g).len(), 1);
}

#[test]
fn own_export_wins_over_a_star_re_export_of_the_same_name() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        (
            "m/index.ts",
            "export const a = 2;\nexport * from '../lib/x';\n",
        ),
        ("app/one.ts", "import { a } from '../m';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn ambiguous_star_sources_are_skipped() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/y.ts", "export const a = 2;\n"),
        (
            "lib/index.ts",
            "export * from './x';\nexport * from './y';\n",
        ),
        ("app/one.ts", "import { a } from '../lib';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn an_unresolvable_star_source_makes_star_derived_names_uncertain() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        (
            "lib/index.ts",
            "export * from './x';\nexport * from 'some-external-package';\n",
        ),
        ("app/one.ts", "import { a } from '../lib';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn star_re_exports_never_carry_default() {
    let f = files(vec![
        ("lib/x.ts", "export default function d() {}\n"),
        ("lib/index.ts", "export * from './x';\n"),
        ("app/one.ts", "import D from '../lib';\n"),
        ("app/two.ts", "import D from '../lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn star_reaching_one_origin_through_two_levels_is_not_ambiguous() {
    // Only ONE star source supplies `a` (the other supplies `b`).
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/y.ts", "export const b = 1;\n"),
        (
            "lib/index.ts",
            "export * from './x';\nexport * from './y';\n",
        ),
        ("app/one.ts", "import { a } from '../lib';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(run(&f).len(), 1);
}

#[test]
fn star_re_export_cycle_terminates_and_is_skipped() {
    let f = files(vec![
        ("lib/m.ts", "export * from './n';\n"),
        ("lib/n.ts", "export * from './m';\n"),
        ("app/one.ts", "import { a } from '../lib/m';\n"),
        ("app/two.ts", "import { a } from '../lib/n';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn named_re_export_cycle_terminates_and_is_skipped() {
    let f = files(vec![
        ("lib/m.ts", "export { a } from './n';\n"),
        ("lib/n.ts", "export { a } from './m';\n"),
        ("app/one.ts", "import { a } from '../lib/m';\n"),
        ("app/two.ts", "import { a } from '../lib/n';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn namespace_side_effect_dynamic_and_re_export_statements_are_not_importers() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/ns.ts", "import * as x from '../lib/x';\n"),
            ("app/fx.ts", "import '../lib/x';\n"),
            ("app/dyn.ts", "const m = import('../lib/x');\n"),
            ("app/cjs.js", "const m = require('../lib/x');\n"),
            // A re-export statement is a graph edge, not a consumer.
            ("other/barrel.ts", "export { a } from '../lib/x';\n"),
        ],
    );
    assert!(run(&f).is_empty());
}

#[test]
fn unresolvable_and_external_specifiers_are_ignored() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/ext.ts", "import { a } from 'some-package';\n"),
            ("app/missing.ts", "import { a } from '../nowhere';\n"),
        ],
    );
    assert!(run(&f).is_empty());
}

#[test]
fn a_symbol_that_is_not_defined_in_the_target_is_ignored() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { nothere } from '../lib/x';\n"),
        ],
    );
    assert!(run(&f).is_empty());
}

#[test]
fn a_repo_root_re_exporter_excludes_every_importer() {
    // A re-exporter at the repo root (directory "") owns the whole repo as its subtree.
    // Documented false negative.
    let f = files(vec![
        ("src/x.ts", "export const a = 1;\n"),
        ("index.ts", "export { a } from './src/x';\n"),
        ("app/one.ts", "import { a } from '../index';\n"),
        ("app/two.ts", "import { a } from '../src/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn importing_the_same_name_twice_from_one_path_is_one_path() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![(
            "app/one.ts",
            "import { a } from '../lib';\nimport { a as again } from '../lib';\n",
        )],
    );
    assert!(run(&f).is_empty());
}

// ── review fixes ───────────────────────────────────────────────────────────

#[test]
fn safe_twin_type_only_barrel_does_not_make_a_value_path() {
    // The value `User` and the type `User` share a name. The barrel re-exports ONLY the
    // type, so the value importer has no barrel path available: not a split.
    for barrel in [
        "export type { User } from './user';\n",
        "export { type User } from './user';\n",
    ] {
        let f = files(vec![
            (
                "lib/user.ts",
                "export const User = 1;\nexport type User = number;\n",
            ),
            ("lib/index.ts", barrel),
            ("app/one.ts", "import type { User } from '../lib';\n"),
            ("app/two.ts", "import { User } from '../lib/user';\n"),
        ]);
        assert!(run(&f).is_empty(), "{barrel}");
    }
}

#[test]
fn a_type_only_re_export_in_a_star_chain_is_skipped_too() {
    let f = files(vec![
        ("lib/user.ts", "export const User = 1;\n"),
        ("lib/inner.ts", "export type { User } from './user';\n"),
        ("lib/index.ts", "export * from './inner';\n"),
        ("app/one.ts", "import { User } from '../lib';\n"),
        ("app/two.ts", "import { User } from '../lib/user';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn only_value_imports_are_paths_to_a_symbol() {
    let f = files(vec![
        ("lib/user.ts", "export class User {}\n"),
        ("lib/index.ts", "export { User } from './user';\n"),
        ("app/one.ts", "import type { User } from '../lib';\n"),
        ("app/two.ts", "import { User } from '../lib/user';\n"),
    ]);
    assert!(run(&f).is_empty());
    let g = files(vec![
        ("lib/x.ts", "export const a = 1;\nexport type T = number;\n"),
        ("lib/index.ts", "export { a, type T } from './x';\n"),
        ("app/one.ts", "import { type T, a } from '../lib';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    let vs = run(&g);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].object.as_deref(), Some("a"));
}

#[test]
fn tsconfig_alias_pair_resolves_to_the_longest_match_every_time() {
    // `@acme/ui` and `@acme/ui/*` both match `@acme/ui/Button`; the longer wins, so the
    // two importers reach the barrel and the origin as two different paths, every run.
    let f = files(vec![
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@acme/ui": ["packages/ui/src/index.ts"], "@acme/ui/*": ["packages/ui/src/*"]}}}"#,
        ),
        (
            "packages/ui/src/Button.tsx",
            "export function Button() {}\n",
        ),
        (
            "packages/ui/src/index.ts",
            "export { Button } from './Button';\n",
        ),
        (
            "packages/app/src/a.tsx",
            "import { Button } from '@acme/ui';\n",
        ),
        (
            "packages/app/src/b.tsx",
            "import { Button } from '@acme/ui/Button';\n",
        ),
    ]);
    let first = run(&f);
    assert_eq!(first.len(), 1, "{first:#?}");
    assert!(
        first[0].message.contains("packages/ui/src/Button.tsx")
            && first[0].message.contains("packages/ui/src/index.ts"),
        "{}",
        first[0].message
    );
    for _ in 0..20 {
        assert_eq!(run(&f), first);
    }
}

#[test]
fn a_sibling_package_sharing_an_alias_prefix_is_not_the_aliased_barrel() {
    let f = files(vec![
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@acme/ui": ["packages/ui/src/index.ts"]}}}"#,
        ),
        ("packages/ui/src/Icon.tsx", "export function Icon() {}\n"),
        (
            "packages/ui/src/index.ts",
            "export { Icon } from './Icon';\n",
        ),
        (
            "packages/app/src/a.tsx",
            "import { Icon } from '@acme/ui-icons';\n",
        ),
        (
            "packages/app/src/b.tsx",
            "import { Icon } from '../../ui/src/Icon';\n",
        ),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn nested_tsconfig_alias_is_not_resolved_against_the_repo_root() {
    let f = files(vec![
        (
            "packages/a/tsconfig.json",
            r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@/*": ["src/*"]}}}"#,
        ),
        ("src/lib/x.ts", "export const a = 1;\n"),
        ("src/lib/index.ts", "export { a } from './x';\n"),
        ("src/app/one.ts", "import { a } from '../lib';\n"),
        ("packages/a/src/lib/x.ts", "export const a = 2;\n"),
        ("packages/a/src/foo.ts", "import { a } from '@/lib/x';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn safe_twin_origin_siblings_importing_directly_while_the_barrel_is_elsewhere() {
    let f = files(vec![
        ("src/utils/format.ts", "export const fmt = 1;\n"),
        (
            "src/utils/money.ts",
            "import { fmt } from './format';\nexport const money = fmt;\n",
        ),
        (
            "src/shared/index.ts",
            "export { fmt } from '../utils/format';\n",
        ),
        ("src/pages/home.ts", "import { fmt } from '../shared';\n"),
        ("src/pages/about.ts", "import { fmt } from '../shared';\n"),
    ]);
    assert!(run(&f).is_empty());
    let g = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/y.ts", "import { a } from './x';\n"),
        ("lib/public/index.ts", "export { a } from '../x';\n"),
        ("app/one.ts", "import { a } from '../lib/public';\n"),
    ]);
    assert!(run(&g).is_empty());
}

#[test]
fn test_fixture_mock_e2e_and_story_locations_are_excluded() {
    for test_path in [
        "fixtures/one.ts",
        "testdata/one.ts",
        "benches/one.ts",
        "e2e/one.ts",
        "cypress/e2e/one.cy.ts",
        "app/one.cy.ts",
        "src/__mocks__/one.ts",
        "stories/Button.stories.tsx",
        "app/Button.stories.tsx",
    ] {
        let depth = test_path.matches('/').count();
        let up = "../".repeat(depth);
        let importer = format!("import {{ a }} from '{up}lib/x';\n");
        let f = lib_with(
            "export { a } from './x';\n",
            vec![
                ("app/real.ts", "import { a } from '../lib';\n"),
                (test_path, importer.as_str()),
            ],
        );
        assert!(run(&f).is_empty(), "{test_path} must be excluded");
    }
}

#[test]
fn committed_compiled_js_beside_its_ts_source_is_build_output_not_a_path() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/x.js", "export const a = 1;\n"),
        ("lib/index.ts", "export { a } from './x';\n"),
        ("lib/index.js", "export { a } from './x';\n"),
        ("app/one.ts", "import { a } from '../lib';\n"),
        ("app/two.js", "import { a } from '../lib/x.js';\n"),
        ("app/three.js", "import { a } from '../lib/index.js';\n"),
    ]);
    assert!(run(&f).is_empty());
    // A .js with NO ts sibling is real source and still counts.
    let g = files(vec![
        ("lib/x.js", "export const a = 1;\n"),
        ("lib/index.js", "export { a } from './x';\n"),
        ("app/one.js", "import { a } from '../lib';\n"),
        ("app/two.js", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(run(&g).len(), 1);
}

#[test]
fn an_exported_imported_binding_is_attributed_to_its_real_origin() {
    let f = files(vec![
        ("lib/x.ts", "export const a = 1;\n"),
        ("lib/index.ts", "import { a } from './x';\nexport { a };\n"),
        ("lib2/index.ts", "export { a } from '../lib';\n"),
        ("app/one.ts", "import { a } from '../lib';\n"),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
        ("app/three.ts", "import { a } from '../lib2';\n"),
    ]);
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(
        vs[0].message.contains("defined in `lib/x.ts`"),
        "{}",
        vs[0].message
    );
    assert!(vs[0].message.contains("lib2/index.ts"), "{}", vs[0].message);
}

#[test]
fn a_type_only_import_that_is_re_exported_is_a_type_only_edge() {
    let f = files(vec![
        (
            "lib/user.ts",
            "export const User = 1;\nexport type User = number;\n",
        ),
        (
            "lib/index.ts",
            "import type { User } from './user';\nexport { User };\n",
        ),
        ("app/one.ts", "import type { User } from '../lib';\n"),
        ("app/two.ts", "import { User } from '../lib/user';\n"),
    ]);
    assert!(run(&f).is_empty());
}

#[test]
fn message_fix_sentence_covers_both_choices_of_home() {
    let f = lib_with(
        "export { a } from './x';\n",
        vec![
            ("app/one.ts", "import { a } from '../lib';\n"),
            ("app/two.ts", "import { a } from '../lib/x';\n"),
        ],
    );
    let m = &run(&f)[0].message;
    for needle in [
        "Pick one home",
        "route every importer through it",
        "remove the re-export",
    ] {
        assert!(m.contains(needle), "{needle} missing: {m}");
    }
}

// ── robustness ─────────────────────────────────────────────────────────────

#[test]
fn malformed_input_does_not_panic() {
    let f = files(vec![
        ("lib/broken.ts", "export { a as } from"),
        ("lib/broken2.ts", "export * from"),
        ("lib/index.ts", "export {{{ not typescript"),
        ("app/one.ts", "import { from '../lib"),
        ("app/two.tsx", "import {a} from '../lib/broken'; <<<>>>"),
        ("app/bin.js", "\u{0}\u{1}\u{2}"),
        ("tsconfig.json", "{ not json"),
    ]);
    let _ = run(&f);
}

#[test]
fn empty_file_set_does_not_panic() {
    assert!(run(&[]).is_empty());
}

// ── contract ───────────────────────────────────────────────────────────────

#[test]
fn checker_answers_its_rule_id_and_scopes_to_ecma_files() {
    assert_eq!(OneImportPathChecker.rule_ids(), &[RULE_ONE_IMPORT_PATH]);
    assert!(crate::arch_checker::checker_applies(
        &OneImportPathChecker,
        &files(vec![("src/a.ts", "")])
    ));
    for ext in ["tsx", "js", "jsx", "mjs", "cjs"] {
        let p = format!("src/a.{ext}");
        assert!(
            crate::arch_checker::checker_applies(&OneImportPathChecker, &files(vec![(&p, "")])),
            "{ext}"
        );
    }
    assert!(!crate::arch_checker::checker_applies(
        &OneImportPathChecker,
        &files(vec![("README.md", ""), ("src/a.py", ""), ("src/a.rs", "")])
    ));
}

/// A re-export chain deeper than the search limit is unprovable from its top, but a file
/// nearer the end of the chain is not: a depth-limited answer must not be remembered and
/// served to a later, shallower import of the same symbol.
#[test]
fn a_too_deep_chain_does_not_poison_a_later_shallow_import() {
    let last = MAX_CHAIN_DEPTH + 2;
    let mut v: Vec<(String, String)> = (0..last)
        .map(|i| {
            (
                format!("lib/c{i}.ts"),
                format!("export {{ a }} from './c{}';\n", i + 1),
            )
        })
        .collect();
    v.push((
        format!("lib/c{last}.ts"),
        "export function a() {}\n".to_string(),
    ));
    // The deep import is read first, then two shallow ones through different files.
    v.push((
        "app/deep.ts".to_string(),
        "import { a } from '../lib/c0';\n".to_string(),
    ));
    v.push((
        "app/mid.ts".to_string(),
        format!("import {{ a }} from '../lib/c{}';\n", last - 10),
    ));
    v.push((
        "app/origin.ts".to_string(),
        format!("import {{ a }} from '../lib/c{last}';\n"),
    ));
    let vs = run(&v);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(vs[0].message.contains("app/mid.ts"), "{}", vs[0].message);
    assert!(vs[0].message.contains("app/origin.ts"), "{}", vs[0].message);
}
