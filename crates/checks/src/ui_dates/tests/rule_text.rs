//! The cases the text of UI-UTC-DATES-1 names as correct, as not determined and as a fault.

use super::*;

const SPA: &str = r#"{"dependencies":{"react":"19","vite":"7"}}"#;
const NEXT: &str = r#"{"dependencies":{"react":"19","next":"16"}}"#;
const API: &str = r#"{"dependencies":{"express":"5"}}"#;

fn grades(package: &str, path: &str, source: &str) -> Vec<ViolationGrade> {
    let f = files(vec![("package.json", package), (path, source)]);
    UtcDatesChecker
        .check(&view(&f))
        .iter()
        .map(|v| v.grade)
        .collect()
}

const CALLS: [&str; 4] = [
    "new Date(row.createdAt).toLocaleString()",
    "createdAt.toLocaleDateString('en-US', { dateStyle: 'medium' })",
    "createdAt.toLocaleTimeString()",
    "new Intl.DateTimeFormat('en-US').format(createdAt)",
];

#[test]
fn formatting_in_code_that_runs_only_in_the_browser_is_correct() {
    for call in CALLS {
        let cell = format!("export const Cell = ({{ row, createdAt }}) => <td>{{{call}}}</td>;\n");
        assert!(grades(SPA, "src/Cell.tsx", &cell).is_empty(), "{call}");
        let vanilla = format!("render({call});\n");
        assert!(grades(NEXT, "public/embed.js", &vanilla).is_empty());
    }
}

#[test]
fn a_time_made_after_loading_is_correct_in_a_server_rendered_app() {
    for body in [
        "useEffect(() => { setLabel(new Date(iso).toLocaleString()); }, [iso]);",
        "const handleClick = () => show(new Date(iso).toLocaleString());",
        "const a = <button onClick={() => show(new Date(iso).toLocaleString())} />;",
        "const a = mounted ? new Date(iso).toLocaleString() : '';",
        "const a = mounted && new Date(iso).toLocaleString();",
    ] {
        let src = format!("'use client';\nexport function T({{ iso, mounted }}) {{ {body} }}\n");
        assert!(grades(NEXT, "components/T.tsx", &src).is_empty(), "{body}");
    }
}

#[test]
fn a_component_that_may_also_run_on_the_server_is_held_for_review() {
    let src = "export const T = ({ iso }) => <i>{new Date(iso).toLocaleString()}</i>;\n";
    for source in [src.to_string(), format!("'use client';\n{src}")] {
        assert_eq!(
            grades(NEXT, "components/T.tsx", &source),
            [ViolationGrade::Review]
        );
    }
}

#[test]
fn a_server_that_names_no_zone_is_a_defect() {
    let line = "const s = new Date(order.paidAt).toLocaleString('en-US');\n";
    for (package, path, head) in [
        (NEXT, "app/orders/page.tsx", ""),
        (NEXT, "src/app/orders/route.ts", ""),
        (NEXT, "pages/api/orders.ts", ""),
        (NEXT, "lib/mail.ts", "import { Resend } from 'resend';\n"),
        (NEXT, "lib/act.ts", "'use server';\n"),
        (API, "src/invoice.ts", ""),
        (SPA, "supabase/functions/remind/index.ts", ""),
        (SPA, "server/mail.ts", ""),
    ] {
        let source = format!("{head}{line}");
        assert_eq!(
            grades(package, path, &source),
            [ViolationGrade::Defect],
            "{path}"
        );
    }
    let zoned = "const s = new Date(x).toLocaleString('en-US', { timeZone: 'UTC' });\n";
    assert!(grades(API, "src/invoice.ts", zoned).is_empty());
}

#[test]
fn options_that_are_not_seen_may_name_the_zone() {
    for line in [
        "const s = createdAt.toLocaleString('en-US', options);\n",
        "const s = createdAt.toLocaleString('en-US', { ...options });\n",
    ] {
        assert_eq!(grades(API, "src/a.ts", line), [ViolationGrade::Review]);
    }
}

#[test]
fn a_plain_date_read_as_a_moment_is_a_defect_in_the_browser_too() {
    let line = "const s = new Date('2000-05-01').toLocaleDateString();\n";
    assert_eq!(grades(SPA, "src/a.ts", line), [ViolationGrade::Defect]);
    // A local time, and a named zone, keep the day.
    for line in [
        "const s = new Date('2000-05-01T00:00:00').toLocaleDateString();\n",
        "const s = new Date('2000-05-01').toLocaleDateString('en', { timeZone: 'UTC' });\n",
    ] {
        assert!(grades(SPA, "src/a.ts", line).is_empty(), "{line}");
    }
}

#[test]
fn a_value_named_like_a_plain_date_is_held_for_review_in_the_browser() {
    for name in [
        "user.birthday",
        "invoice.dueDate",
        "invoice.due_date",
        "dateOfBirth",
    ] {
        let line = format!("const s = new Date({name}).toLocaleDateString();\n");
        assert_eq!(
            grades(SPA, "src/a.ts", &line),
            [ViolationGrade::Review],
            "{name}"
        );
    }
}

#[test]
fn a_number_is_no_date() {
    for line in [
        "const s = total.toLocaleString();\n",
        "const s = (a + b).toLocaleString('en-US');\n",
        "const s = rows.length.toLocaleString();\n",
    ] {
        assert!(grades(API, "src/a.ts", line).is_empty(), "{line}");
    }
}

#[test]
fn tests_and_stories_show_nothing_to_people() {
    let line = "expect(new Date(x).toLocaleString()).toBe('a');\n";
    assert!(grades(API, "src/a.test.ts", line).is_empty());
    assert!(grades(NEXT, "src/a.stories.tsx", line).is_empty());
}
