//! The cases the text of ARCH-ONE-IMPORT-PATH-1 names as correct, and the ones the imports alone
//! cannot settle.

use super::*;

fn run(pairs: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    OneImportPathChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

const ORIGIN: (&str, &str) = ("lib/x.ts", "export const a = 1;\n");
const BARREL: (&str, &str) = (
    "lib/index.ts",
    "export { a } from './x';\nexport const other = 2;\n",
);
const VIA_BARREL: (&str, &str) = ("app/one.ts", "import { a } from '../lib';\n");

fn with(extra: &[(&str, &str)]) -> Vec<ArchViolation> {
    let mut files = vec![ORIGIN, BARREL, VIA_BARREL];
    files.extend_from_slice(extra);
    run(&files)
}

// ── correct, not a fault ───────────────────────────────────────────────────

#[test]
fn a_type_only_import_is_no_second_path() {
    for direct in [
        "import type { a } from '../lib/x';\n",
        "import { type a } from '../lib/x';\n",
    ] {
        assert!(with(&[("app/two.ts", direct)]).is_empty(), "{direct}");
    }
}

#[test]
fn mocks_scripts_and_examples_are_not_application_code() {
    for path in [
        "mocks/two.ts",
        "scripts/two.ts",
        "examples/two.ts",
        "app/two.mock.ts",
        "app/two.e2e.ts",
    ] {
        assert!(
            with(&[(path, "import { a } from '../lib/x';\n")]).is_empty(),
            "{path}"
        );
    }
}

#[test]
fn a_direct_import_that_avoids_an_import_cycle_is_quiet() {
    // The barrel loads `feature/panel`, which loads `app/two`: through the barrel `app/two`
    // would import itself.
    let vs = run(&[
        ORIGIN,
        (
            "lib/index.ts",
            "export { a } from './x';\nexport { panel } from '../feature/panel';\n",
        ),
        (
            "feature/panel.ts",
            "import { two } from '../app/two';\nexport const panel = two;\n",
        ),
        VIA_BARREL,
        (
            "app/two.ts",
            "import { a } from '../lib/x';\nexport const two = a;\n",
        ),
    ]);
    assert!(vs.is_empty(), "{vs:#?}");
}

#[test]
fn the_entry_point_of_a_package_is_for_code_outside_the_package() {
    let vs = run(&[
        ("package.json", r#"{ "private": true }"#),
        (
            "packages/core/package.json",
            r#"{ "name": "@acme/core", "main": "src/index.ts" }"#,
        ),
        ("packages/core/src/x.ts", "export const a = 1;\n"),
        ("packages/core/src/index.ts", "export { a } from './x';\n"),
        (
            "packages/core/bin/run.ts",
            "import { a } from '../src/x';\n",
        ),
        (
            "apps/web/one.ts",
            "import { a } from '../../packages/core/src';\n",
        ),
    ]);
    assert!(vs.is_empty(), "{vs:#?}");
}

// ── not determined: held for a person ──────────────────────────────────────

#[test]
fn a_direct_import_whose_reason_the_imports_cannot_show_is_held_for_review() {
    let vs = with(&[("app/two.ts", "import { a } from '../lib/x';\n")]);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].grade, ViolationGrade::Review);
    assert!(vs[0].message.contains("on purpose"), "{}", vs[0].message);
}

#[test]
fn a_comment_at_the_direct_import_may_be_the_reason() {
    for direct in [
        "import { other } from '../lib';\n// keeps the heavy charts out of this page\nimport { a } from '../lib/x';\n",
        "import { other } from '../lib';\nimport { a } from '../lib/x'; // avoids the charts\n",
        "import { other } from '../lib';\n/* avoids\n * the charts\n */\nimport { a } from '../lib/x';\n",
    ] {
        let vs = with(&[("app/two.ts", direct)]);
        assert_eq!(vs.len(), 1, "{direct}");
        assert_eq!(vs[0].grade, ViolationGrade::Review, "{direct}");
    }
}

// ── the fault ──────────────────────────────────────────────────────────────

#[test]
fn a_file_that_loads_the_barrel_anyway_has_no_reason_to_go_around_it() {
    for direct in [
        "import { other } from '../lib';\nimport { a } from '../lib/x';\n",
        "import * as lib from '../lib';\nimport { a } from '../lib/x';\n",
        "import { a } from '../lib/x';\nimport { a as b } from '../lib';\n",
    ] {
        let vs = with(&[("app/two.ts", direct)]);
        assert_eq!(vs.len(), 1, "{direct}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect, "{direct}");
        assert!(
            vs[0].message.contains("`app/two.ts` loads `lib/index.ts`"),
            "{}",
            vs[0].message
        );
    }
}

#[test]
fn loading_the_origin_for_another_symbol_says_nothing_about_the_barrel_import() {
    // `app/one` takes `a` from the barrel and an unexported-by-the-barrel name from the file.
    let vs = run(&[
        ("lib/x.ts", "export const a = 1;\nexport const inner = 2;\n"),
        BARREL,
        (
            "app/one.ts",
            "import { a } from '../lib';\nimport { inner } from '../lib/x';\n",
        ),
        ("app/two.ts", "import { a } from '../lib/x';\n"),
    ]);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].grade, ViolationGrade::Review);
}

#[test]
fn a_type_only_import_of_the_barrel_does_not_load_it() {
    let vs = with(&[(
        "app/two.ts",
        "import type { T } from '../lib';\nimport { a } from '../lib/x';\n",
    )]);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].grade, ViolationGrade::Review);
}
