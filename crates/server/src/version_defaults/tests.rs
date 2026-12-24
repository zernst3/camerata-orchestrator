//! #1639: each default with an old project, a new one, a new one that turns the default off and
//! one with an unclear version. Every project here is made up.

use std::path::Path;

use super::*;

const STRICT: &str = "JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1";
const ON_PUSH: &str = "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1";
const STANDALONE: &str = "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1";

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn row(rule_id: &str, path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/shop".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        ..Finding::default()
    }
}

struct Settled {
    kept: usize,
    aside: Vec<Finding>,
    notes: Vec<CoverageNote>,
    ledger: crate::scan_ledger::ScanLedger,
}

fn settle_in(root: &Path, rows: Vec<Finding>) -> Settled {
    let mut ledger = crate::scan_ledger::ScanLedger::new();
    let (mut aside, mut notes) = (Vec::new(), Vec::new());
    let kept = settle(rows, "acme/shop", root, &mut ledger, &mut aside, &mut notes).len();
    Settled {
        kept,
        aside,
        notes,
        ledger,
    }
}

fn reported(files: &[(&str, &str)], row: Finding) -> Settled {
    settle_in(project(files).path(), vec![row])
}

fn assert_reported(s: &Settled, what: &str) {
    assert_eq!((s.kept, s.aside.len()), (1, 0), "{what}: still reported");
    assert!(s.notes.is_empty(), "{what}: no coverage line");
}

fn assert_silent(s: &Settled, what: &str) {
    assert_eq!((s.kept, s.aside.len()), (0, 1), "{what}: not reported");
    assert_eq!(
        crate::engine_discard::reason_of(&s.aside[0]),
        Some(crate::engine_discard::VERSION_DEFAULT),
        "{what}"
    );
    assert!(s.notes.is_empty(), "{what}: no coverage line");
}

fn assert_not_determined(s: &Settled, what: &str) {
    assert_eq!((s.kept, s.aside.len()), (0, 1), "{what}: not reported");
    assert_eq!(
        crate::engine_discard::reason_of(&s.aside[0]),
        Some(crate::engine_discard::VERSION_NOT_DETERMINED),
        "{what}"
    );
    assert_eq!(s.notes.len(), 1, "{what}: one coverage line");
    assert_eq!(s.notes[0].repo.as_deref(), Some("acme/shop"));
}

fn typescript(range: &str) -> String {
    format!(r#"{{ "devDependencies": {{ "typescript": "{range}" }} }}"#)
}

fn angular(range: &str) -> String {
    format!(r#"{{ "dependencies": {{ "@angular/core": "{range}" }} }}"#)
}

const LOOSE: &str = r#"{ "compilerOptions": { "target": "es2023" } }"#;

// ── TypeScript ───────────────────────────────────────────────────────────────────────────────

#[test]
fn strict_old_new_turned_off_and_unclear() {
    let at = || row(STRICT, "tsconfig.json", 1);
    let with = |range: &str, config: &str| {
        reported(
            &[
                ("package.json", &typescript(range)),
                ("tsconfig.json", config),
            ],
            at(),
        )
    };
    assert_reported(&with("^5.9.0", LOOSE), "TypeScript 5");
    assert_silent(&with("^6.0.0", LOOSE), "TypeScript 6");
    assert_silent(&with("~7.0.2", LOOSE), "TypeScript 7");
    assert_reported(
        &with("~7.0.2", r#"{ "compilerOptions": { "strict": false } }"#),
        "TypeScript 7 with strict off",
    );
    assert_reported(
        &with(
            "^6.0.0",
            r#"{ "compilerOptions": { "strictNullChecks": false } }"#,
        ),
        "TypeScript 6 with one flag of the family off",
    );
    assert_not_determined(&with(">=5.0.0", LOOSE), "a range on both sides");
    assert_not_determined(&with("latest", LOOSE), "a tag");
    assert_not_determined(
        &reported(&[("tsconfig.json", LOOSE)], at()),
        "no package.json",
    );
}

#[test]
fn the_version_comes_from_the_lockfile_before_the_range() {
    for (lock, old, new) in [
        (
            "package-lock.json",
            r#"{ "packages": { "node_modules/typescript": { "version": "5.9.3" } } }"#,
            r#"{ "packages": { "node_modules/typescript": { "version": "6.0.2" } } }"#,
        ),
        (
            "package-lock.json",
            r#"{ "dependencies": { "typescript": { "version": "5.9.3" } } }"#,
            r#"{ "dependencies": { "typescript": { "version": "6.0.2" } } }"#,
        ),
        (
            "yarn.lock",
            "ts-api-utils@^2.0.0:\n  version \"2.1.0\"\n\ntypescript@>=5:\n  version \"5.9.3\"\n",
            "\"typescript@npm:>=5\":\n  version: 6.0.2\n  resolution: \"typescript@npm:6.0.2\"\n",
        ),
        (
            "pnpm-lock.yaml",
            "packages:\n\n  typescript@5.9.3:\n    engines: {node: '>=14.17'}\n",
            "packages:\n\n  typescript@6.0.2:\n    engines: {node: '>=14.17'}\n",
        ),
        (
            "bun.lock",
            r#"{ "packages": { "typescript": ["typescript@5.9.3", "", {}, "sha512-x"], } }"#,
            r#"{ "packages": { "typescript": ["typescript@6.0.2", "", {}, "sha512-x"], } }"#,
        ),
    ] {
        let with = |lock_text: &str| {
            reported(
                &[
                    ("package.json", &typescript(">=5")),
                    ("tsconfig.json", LOOSE),
                    (lock, lock_text),
                ],
                row(STRICT, "tsconfig.json", 1),
            )
        };
        assert_reported(&with(old), lock);
        assert_silent(&with(new), lock);
        // A lockfile that says nothing leaves the range, which is on both sides here.
        assert_not_determined(&with("{}"), lock);
    }
}

#[test]
fn a_workspace_member_is_read_with_its_own_version() {
    let dir = project(&[
        ("package.json", r#"{ "workspaces": ["apps/*"] }"#),
        (
            "package-lock.json",
            r#"{ "packages": {
                "node_modules/typescript": { "version": "5.9.3" },
                "apps/new/node_modules/typescript": { "version": "6.0.2" } } }"#,
        ),
        ("apps/old/package.json", &typescript("^5.0.0")),
        ("apps/old/tsconfig.json", LOOSE),
        ("apps/new/package.json", &typescript("^6.0.0")),
        ("apps/new/tsconfig.json", LOOSE),
    ]);
    assert_reported(
        &settle_in(dir.path(), vec![row(STRICT, "apps/old/tsconfig.json", 1)]),
        "the member on 5",
    );
    assert_silent(
        &settle_in(dir.path(), vec![row(STRICT, "apps/new/tsconfig.json", 1)]),
        "the member on 6",
    );
}

#[test]
fn a_config_is_read_with_what_it_extends() {
    let with = |config: &str, base: &str| {
        reported(
            &[
                ("package.json", &typescript("^6.0.0")),
                ("tsconfig.app.json", config),
                ("tsconfig.base.json", base),
            ],
            row(STRICT, "tsconfig.app.json", 1),
        )
    };
    let extends = r#"{
        // the shared options
        "extends": "./tsconfig.base",
    }"#;
    assert_silent(&with(extends, LOOSE), "nothing in the chain sets it");
    assert_reported(
        &with(extends, r#"{ "compilerOptions": { "strict": false } }"#),
        "the base turns it off",
    );
    assert_not_determined(
        &with(r#"{ "extends": "@acme/tsconfig/base.json" }"#, LOOSE),
        "a base from a package",
    );
}

#[test]
fn an_old_project_with_a_base_nobody_can_read_is_reported_as_before() {
    assert_reported(
        &reported(
            &[
                ("package.json", &typescript("^5.9.0")),
                (
                    "tsconfig.json",
                    r#"{ "extends": "@acme/tsconfig/base.json" }"#,
                ),
            ],
            row(STRICT, "tsconfig.json", 1),
        ),
        "TypeScript 5",
    );
}

#[test]
fn a_strict_mode_row_about_something_else_is_never_set_aside() {
    // The rule also asks for a type check in CI. That does not depend on the version.
    assert_reported(
        &reported(
            &[
                ("package.json", &typescript("^6.0.0")),
                ("tsconfig.json", LOOSE),
                (".github/workflows/ci.yml", "jobs: {}\n"),
            ],
            row(STRICT, ".github/workflows/ci.yml", 1),
        ),
        "no type check in CI",
    );
}

// ── Angular ──────────────────────────────────────────────────────────────────────────────────

const PLAIN: &str = "import { Component } from '@angular/core';

@Component({
  selector: 'app-cart',
  template: `<p (click)=\"add()\">standalone: changeDetection: {{ n }}</p>`,
})
export class CartComponent {
  n = 0;
  add() { setTimeout(() => { this.n++; }); }
}
";

fn component(range: &str, text: &str, row: Finding) -> Settled {
    reported(
        &[
            ("package.json", &angular(range)),
            ("src/cart.component.ts", text),
        ],
        row,
    )
}

fn with_line(line: &str) -> String {
    PLAIN.replace("  selector:", &format!("  {line}\n  selector:"))
}

#[test]
fn on_push_old_new_turned_off_and_unclear() {
    let at = || row(ON_PUSH, "src/cart.component.ts", 3);
    assert_reported(&component("^21.0.0", PLAIN, at()), "Angular 21");
    assert_silent(&component("^22.0.0", PLAIN, at()), "Angular 22");
    for off in ["Eager", "Default"] {
        let text = with_line(&format!("changeDetection: ChangeDetectionStrategy.{off},"));
        assert_reported(&component("^22.0.0", &text, at()), off);
    }
    assert_not_determined(&component(">=20", PLAIN, at()), "a range on both sides");
}

#[test]
fn standalone_old_new_turned_off_and_unclear() {
    let at = || row(STANDALONE, "src/cart.component.ts", 3);
    assert_reported(&component("^18.2.0", PLAIN, at()), "Angular 18");
    assert_silent(&component("^19.0.0", PLAIN, at()), "Angular 19");
    assert_reported(
        &component("^19.0.0", &with_line("standalone: false,"), at()),
        "Angular 19 with standalone off",
    );
    assert_not_determined(&component("*", PLAIN, at()), "any version");
}

#[test]
fn a_row_on_the_class_body_is_never_set_aside() {
    // State changed in a timer without a signal does not reach an `OnPush` view: a real problem
    // in Angular 22 too, and not about the missing line.
    assert_reported(
        &component("^22.0.0", PLAIN, row(ON_PUSH, "src/cart.component.ts", 9)),
        "the class body",
    );
}

#[test]
fn each_component_of_a_file_is_read_on_its_own() {
    let off = with_line("changeDetection: ChangeDetectionStrategy.Eager,");
    let both = format!("{off}\n{PLAIN}");
    let second = off.lines().count() + 4;
    assert_reported(
        &component("^22.0.0", &both, row(ON_PUSH, "src/cart.component.ts", 3)),
        "the first turns it off",
    );
    assert_silent(
        &component(
            "^22.0.0",
            &both,
            row(ON_PUSH, "src/cart.component.ts", second),
        ),
        "the second does not",
    );
    assert_reported(
        &component("^22.0.0", &both, row(ON_PUSH, "src/cart.component.ts", 1)),
        "a row on the whole file",
    );
}

#[test]
fn a_row_judged_against_the_other_option_is_never_set_aside() {
    // A project that declares its components in modules: one that is standalone by default is the
    // odd one out.
    let mut other = row(STANDALONE, "src/cart.component.ts", 3);
    other.evaluated_option_id = Some("all-components-are-declared-in-ngmodules-with-tran".into());
    assert_reported(&component("^19.0.0", PLAIN, other), "the module option");

    let mut ours = row(STANDALONE, "src/cart.component.ts", 3);
    ours.evaluated_option_id = Some("components-are-standalone-with-explicit-dependenc".into());
    assert_silent(&component("^19.0.0", PLAIN, ours), "the standalone option");
}

// ── The books ────────────────────────────────────────────────────────────────────────────────

#[test]
fn set_aside_rows_are_counted_and_one_note_stands_for_a_rule() {
    let dir = project(&[
        ("a/tsconfig.json", LOOSE),
        ("b/tsconfig.json", LOOSE),
        ("src/x.ts", "export const x = 1;\n"),
    ]);
    let s = settle_in(
        dir.path(),
        vec![
            row(STRICT, "a/tsconfig.json", 1),
            row("SOME-OTHER-RULE-1", "src/x.ts", 1),
            row(STRICT, "b/tsconfig.json", 1),
        ],
    );
    assert_eq!((s.kept, s.aside.len(), s.notes.len()), (1, 2, 1));
    let stage = s
        .ledger
        .stages()
        .iter()
        .find(|e| e.stage == STAGE)
        .expect("the stage is in the ledger");
    assert_eq!((stage.rows_in, stage.rows_out), (3, 1));
    assert_eq!(
        stage.other,
        vec![("version_default_excluded".to_string(), 2)]
    );
}

#[test]
fn the_coverage_line_is_written_for_the_client() {
    for rule in RULES {
        let note = CoverageNote {
            tool: VERSION_DEFAULT_NOTE_TOOL.to_string(),
            message: rule.not_determined.to_string(),
            repo: Some("acme/shop".to_string()),
            tool_failed: false,
        };
        let lines = crate::report_export::tool_coverage_disclosures(&[note], 1);
        assert_eq!(lines, vec![rule.not_determined.to_string()]);
        let text = &lines[0];
        assert!(text.contains("inspection") && !text.to_lowercase().contains("scan"));
        assert!(!text.contains(['\u{2013}', '\u{2014}']), "{text}");
    }
}

#[tokio::test]
async fn every_rule_and_option_named_here_is_in_the_library() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    for rule in RULES {
        let found = corpus.get_by_id(rule.rule_id).expect(rule.rule_id);
        if let Some(option) = rule.option_id {
            assert!(
                found.options.iter().any(|o| o.id == option),
                "{} has no option {option}",
                rule.rule_id
            );
        }
    }
}
