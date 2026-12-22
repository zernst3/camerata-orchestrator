//! The optional props the text of STYLE-NEEDLESS-COMPLEXITY-1 names as correct, and the branch
//! that must be there for the fault.

use super::run;
use crate::arch_checker::ArchViolation;

const MANIFEST: (&str, &str) = (
    "package.json",
    r#"{ "name": "web", "private": true, "dependencies": { "react": "18.2.0" } }"#,
);

/// A `Card` with one optional prop `tone`, the given declared type and body, and two callers
/// that pass `value`.
fn card(path: &str, member: &str, body: &str, value: &str) -> Vec<ArchViolation> {
    let source = format!(
        "interface CardProps {{\n  {member};\n  text: string;\n}}\n\nexport function Card({{ tone, text }}: CardProps) {{\n{body}\n}}\n"
    );
    let caller = |name: &str| {
        let up = "../".repeat(1);
        let from = path.trim_start_matches("src/").trim_end_matches(".tsx");
        format!("import {{ Card }} from '{up}{from}';\nexport const {name} = () => <Card text=\"a\" tone={value} />;\n")
    };
    run(&[
        MANIFEST,
        (path, &source),
        ("src/pages/A.tsx", &caller("A")),
        ("src/pages/B.tsx", &caller("B")),
    ])
}

fn plain(member: &str, body: &str, value: &str) -> Vec<ArchViolation> {
    card("src/orders/Card.tsx", member, body, value)
}

const TONE: &str = "tone?: string";
const MISSING: &str =
    "  if (tone === undefined) {\n    return <p>No tone given</p>;\n  }\n  return <b className={tone}>{text}</b>;";

// ── correct, not a fault ───────────────────────────────────────────────────

#[test]
fn an_optional_prop_without_a_branch_for_its_absence_is_correct() {
    for body in [
        "  return <b data-tone={tone}>{text}</b>;",
        "  return <Inner tone={tone}>{text}</Inner>;",
        "  const all = [tone, text];\n  return <b>{all.join(' ')}</b>;",
    ] {
        assert!(plain(TONE, body, "\"red\"").is_empty(), "{body}");
    }
}

#[test]
fn a_plain_default_in_the_body_is_correct() {
    for body in [
        "  return <b className={tone ?? 'grey'}>{text}</b>;",
        "  const shade = tone || DEFAULT_TONE;\n  return <b className={shade}>{text}</b>;",
        "  return <b id={tone ?? useId()}>{text}</b>;",
    ] {
        assert!(plain(TONE, body, "\"red\"").is_empty(), "{body}");
    }
}

#[test]
fn a_test_of_the_value_is_no_branch_for_the_absence() {
    // Every caller passes `tone`, but it can be `false`, `''` or `0`: both branches run.
    for value in ["{false}", "\"\"", "{0}"] {
        for body in [
            "  return tone ? <b>{text}</b> : <i>{text}</i>;",
            "  if (!tone) return null;\n  return <b>{text}</b>;",
            "  return <b>{tone && <i />}</b>;",
        ] {
            assert!(
                plain("tone?: boolean | string | number", body, value).is_empty(),
                "{value}: {body}"
            );
        }
    }
}

#[test]
fn a_passed_null_is_the_absence_the_branch_is_for() {
    let body = "  if (tone == null) return null;\n  return <b>{text}</b>;";
    assert!(plain("tone?: string | null", body, "{null}").is_empty());
}

#[test]
fn an_attribute_of_the_wrapped_html_element_is_correct() {
    let body =
        "  if (tone === undefined) return null;\n  return <b {...{}} tone={tone}>{text}</b>;";
    assert!(plain(TONE, body, "\"red\"").is_empty());
    let source = "\
export function Field({ title, className }: { title?: string; className?: string }) {
  if (!className) return null;
  return title ? <input title={title} /> : <input />;
}
";
    let caller = "import { Field } from '../forms/Field';\nexport const C = () => <Field title=\"a\" className=\"b\" />;\n";
    let vs = run(&[
        MANIFEST,
        ("src/forms/Field.tsx", source),
        ("src/pages/A.tsx", caller),
        ("src/pages/B.tsx", caller),
    ]);
    assert!(vs.is_empty(), "{vs:#?}");
}

#[test]
fn a_component_of_a_shared_or_copied_in_library_is_correct() {
    for path in [
        "src/components/ui/Card.tsx",
        "src/components/shared/Card.tsx",
        "src/design-system/Card.tsx",
        "src/ui/Card.tsx",
    ] {
        assert!(card(path, TONE, MISSING, "\"red\"").is_empty(), "{path}");
    }
}

#[test]
fn a_component_with_one_caller_and_a_test_is_correct() {
    let source = format!(
        "export function Card({{ tone, text }}: {{ tone?: string; text: string }}) {{\n{MISSING}\n}}\n"
    );
    let caller = "import { Card } from '../orders/Card';\nexport const A = () => <Card text=\"a\" tone=\"red\" />;\n";
    let vs = run(&[
        MANIFEST,
        ("src/orders/Card.tsx", &source),
        ("src/pages/A.tsx", caller),
        ("src/pages/A.test.tsx", caller),
    ]);
    assert!(vs.is_empty(), "{vs:#?}");
}

// ── the fault: a branch for an absence no caller produces ──────────────────

#[test]
fn a_branch_for_an_absence_that_never_happens_is_flagged() {
    for body in [
        MISSING,
        "  if (!tone) return <p>No tone given</p>;\n  return <b>{text}</b>;",
        "  if (!text || !tone) return null;\n  return <b>{text}</b>;",
        "  return tone ? <b>{text}</b> : <i>{text}</i>;",
        "  return <b>{tone ?? <i>none</i>}</b>;",
        "  return <b>{typeof tone === 'undefined' ? 'none' : tone}</b>;",
        "  return <b>{tone && <i>{tone}</i>}</b>;",
    ] {
        let vs = plain(TONE, body, "\"red\"");
        assert_eq!(vs.len(), 1, "{body}");
        assert!(
            vs[0].message.contains("handles its absence at line"),
            "{}",
            vs[0].message
        );
    }
}

#[test]
fn a_branch_on_a_props_object_or_a_renamed_prop_is_seen() {
    for source in [
        "export function Card(props: { tone?: string }) {\n  if (props.tone == null) return null;\n  return <b>{props.tone}</b>;\n}\n",
        "export function Card(props: { tone?: string }) {\n  const { tone } = props;\n  if (!tone) return null;\n  return <b>{tone}</b>;\n}\n",
        "export function Card({ tone: shade }: { tone?: string }) {\n  if (!shade) return null;\n  return <b>{shade}</b>;\n}\n",
    ] {
        let caller = "import { Card } from '../orders/Card';\nexport const A = () => <Card tone=\"red\" />;\n";
        let vs = run(&[
            MANIFEST,
            ("src/orders/Card.tsx", source),
            ("src/pages/A.tsx", caller),
            ("src/pages/B.tsx", caller),
        ]);
        assert_eq!(vs.len(), 1, "{source}");
    }
}
