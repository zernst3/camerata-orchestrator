use super::run;
use crate::arch_checker::{ViolationGrade, SEVERITY_MEDIUM};

fn one(src: &str) -> Vec<crate::arch_checker::ArchViolation> {
    run(&[("src/view.ts", src)])
}

// ── the fault: the condition negates a name that is itself a negation ───────

#[test]
fn a_negated_negative_name_is_flagged_with_the_swapped_form() {
    let vs = one("export const label = (notReady: boolean) => !notReady ? 'go' : 'wait';\n");
    assert_eq!(vs.len(), 1, "{vs:#?}");
    let v = &vs[0];
    assert_eq!(v.rule_id, super::RULE_NEEDLESS_COMPLEXITY);
    assert_eq!(v.grade, ViolationGrade::Defect);
    assert_eq!(v.severity, SEVERITY_MEDIUM);
    assert_eq!(v.line, 1);
    assert_eq!(v.object.as_deref(), Some("notReady"));
    assert!(
        v.message
            .contains("`!notReady ? 'go' : 'wait'` is `notReady ? 'wait' : 'go'`"),
        "{}",
        v.message
    );
    assert!(v.message.contains("double negative"), "{}", v.message);
}

#[test]
fn every_spelling_of_a_negative_name_of_the_file_is_covered() {
    for src in [
        "const isNotReady = f();\nconst x = !isNotReady ? a : b;\n",
        "const [notReady, setNotReady] = useState(true);\nconst x = !notReady ? a : b;\n",
        "const hasNoOrders = !n;\nconst x = !hasNoOrders ? a : b;\n",
        "let no_orders = f();\nconst x = !no_orders ? a : b;\n",
        "const cannotPay = f();\nconst x = !cannotPay ? a : b;\n",
        "const f = notReady => !notReady ? a : b;\n",
        "function isNotEmpty(v) { return v; }\nconst x = !isNotEmpty(v) ? a : b;\n",
    ] {
        let vs = one(src);
        assert_eq!(vs.len(), 1, "{src}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect, "{src}");
    }
}

#[test]
fn a_long_conditional_is_described_without_quoting_it() {
    let long = format!(
        "const notReady = f();\nconst x = !notReady ? '{}' : 'b';\n",
        "a".repeat(120)
    );
    let vs = one(&long);
    assert_eq!(vs.len(), 1);
    assert!(
        vs[0].message.starts_with("This conditional on `!notReady`"),
        "{}",
        vs[0].message
    );
}

// ── held: the name may belong to a library ─────────────────────────────────

#[test]
fn a_negative_name_the_file_does_not_declare_is_held_for_review() {
    for src in [
        "const x = !state.notReady ? a : b;\n",
        "const x = !props.hasNoOrders ? a : b;\n",
        "const f = ({ notReady }) => !notReady ? a : b;\n",
        "import { isNotNil } from './guards';\nconst x = !isNotNil(v) ? a : b;\n",
        "const x = !notReady ? a : b;\n",
    ] {
        let vs = one(src);
        assert_eq!(vs.len(), 1, "{src}");
        assert_eq!(vs[0].grade, ViolationGrade::Review, "{src}");
    }
}

// ── correct, not a fault ───────────────────────────────────────────────────

#[test]
fn a_single_negated_condition_is_correct() {
    for (path, src) in [
        ("src/a.ts", "export const l = (isReady: boolean) => !isReady ? 'wait' : 'go';\n"),
        ("src/a.jsx", "const x = !user ? <Login /> : <Dashboard />;\n"),
        ("src/a.js", "const x = !user.active ? 0 : 1;\n"),
        ("src/b.jsx", "const x = !isOpen() ? null : <Panel />;\n"),
        ("src/c.tsx", "const x = !flags[0] ? a : b;\n"),
        (
            "src/View.jsx",
            "export const View = ({ data }) =>\n  !data ? (\n    <Spinner />\n  ) : (\n    <Table rows={data.rows} />\n  );\n",
        ),
    ] {
        assert!(run(&[(path, src)]).is_empty(), "{path}: {src}");
    }
}

#[test]
fn names_of_the_platform_and_of_libraries_are_not_double_negatives() {
    for src in [
        "const f = (disabled) => !disabled ? a : b;\n",
        "const x = !form.isInvalid ? a : b;\n",
        "import { isNotNil } from 'ramda';\nconst x = !isNotNil(v) ? a : b;\n",
        "const x = !form.noValidate ? a : b;\n",
        "const f = (noWrap) => !noWrap ? a : b;\n",
        "const x = !result.notFound ? a : b;\n",
        "const x = !state.hidden ? a : b;\n",
    ] {
        assert!(one(src).is_empty(), "{src}");
    }
}

#[test]
fn a_name_that_only_starts_like_a_negation_is_no_negation() {
    for name in [
        "note",
        "noteOpen",
        "notification",
        "notify",
        "node",
        "nonce",
        "noOfItems",
        "noun",
        "normal",
        "novel",
    ] {
        let src = format!("const {name} = f();\nconst x = !{name} ? a : b;\n");
        assert!(one(&src).is_empty(), "{name}");
    }
}

#[test]
fn comparisons_are_not_negations() {
    for src in [
        "const x = a !== b ? c : d;\n",
        "const x = a != null ? a : d;\n",
        "const x = !(notA && b) ? c : d;\n",
        "const x = !(k in o) ? c : d;\n",
    ] {
        assert!(one(src).is_empty(), "{src}");
    }
}

#[test]
fn double_negation_is_a_coercion() {
    assert!(one("const x = !!notA ? b : c;\n").is_empty());
}

#[test]
fn chains_are_left_alone() {
    for src in [
        "const x = !notA ? b : c ? d : e;\n",
        "const x = c ? d : !notA ? b : e;\n",
        "const x = c ? (!notA ? b : e) : d;\n",
        "const x = !notA ? (c ? d : e) : b;\n",
    ] {
        assert!(one(src).is_empty(), "{src}");
    }
}

#[test]
fn non_null_assertions_and_conditional_types_are_not_negations() {
    assert!(one("const x = maybe! ? a : b;\n").is_empty());
    assert!(one("type T<U> = U extends string ? 'a' : 'b';\n").is_empty());
}

#[test]
fn boolean_branches_are_a_different_smell() {
    assert!(one("const x = !notA ? true : false;\n").is_empty());
}

#[test]
fn if_statements_are_out_of_scope() {
    assert!(one("if (!a) { f(); } else { g(); }\n").is_empty());
}

#[test]
fn test_story_generated_vendored_and_minified_files_are_not_read() {
    let src = "const notReady = f();\nconst x = !notReady ? b : c;\n";
    for path in [
        "src/view.test.ts",
        "src/__tests__/view.ts",
        "src/view.stories.tsx",
        "src/generated/view.ts",
        "node_modules/lib/view.js",
        "dist/view.js",
        "src/view.min.js",
        "src/view.d.ts",
    ] {
        assert!(run(&[(path, src)]).is_empty(), "{path}");
    }
}

#[test]
fn committed_build_output_beside_its_source_is_not_read() {
    let vs = run(&[
        (
            "src/view.ts",
            "const notReady = f();\nexport const x = !notReady ? b : c;\n",
        ),
        (
            "src/view.js",
            "const notReady = f();\nexport const x = !notReady ? b : c;\n",
        ),
    ]);
    assert_eq!(vs.len(), 1);
    assert_eq!(vs[0].file, "src/view.ts");
}
