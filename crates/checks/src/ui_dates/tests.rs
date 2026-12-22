//! The call shapes, and the cases the text of UI-UTC-DATES-1 names.

mod rule_text;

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

#[test]
fn a_date_whose_place_is_not_shown_is_held_for_review() {
    let f = files(vec![(
        "src/components/OrderRow.tsx",
        "const label = order.createdAt.toLocaleString();\n",
    )]);
    let vs = UtcDatesChecker.check(&view(&f));
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].rule_id, RULE_UI_UTC_DATES);
    assert_eq!(vs[0].line, 1);
    assert_eq!(vs[0].grade, ViolationGrade::Review);
    assert!(vs[0].message.contains("[needs review"), "{}", vs[0].message);
}

#[test]
fn flags_intl_datetimeformat() {
    let f = files(vec![(
        "src/lib/foo.ts",
        "new Intl.DateTimeFormat('en-US').format(d);\n",
    )]);
    let vs = UtcDatesChecker.check(&view(&f));
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(vs[0].object.as_deref() == Some("Intl.DateTimeFormat"));
}

#[test]
fn flags_to_locale_date_and_time_string_variants() {
    let f = files(vec![
        ("a.ts", "x.toLocaleDateString();\n"),
        ("b.ts", "x.toLocaleTimeString();\n"),
    ]);
    assert_eq!(UtcDatesChecker.check(&view(&f)).len(), 2);
}

#[test]
fn clean_file_with_no_forbidden_calls_is_untouched() {
    let f = files(vec![(
        "src/lib/dates.ts",
        "export function formatDate(d: Date) { return d.toISOString(); }\n",
    )]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

#[test]
fn ignores_a_line_comment_occurrence() {
    let f = files(vec![(
        "a.ts",
        "// x.toLocaleString() is banned here\nconst y = 1;\n",
    )]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

#[test]
fn ignores_a_block_comment_occurrence_single_line() {
    let f = files(vec![(
        "a.ts",
        "/* x.toLocaleString() banned */\nconst y = 1;\n",
    )]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

#[test]
fn ignores_a_multi_line_block_comment_occurrence() {
    let f = files(vec![(
        "a.ts",
        "/*\n * do not call x.toLocaleString() here\n */\nconst y = 1;\n",
    )]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

#[test]
fn flags_a_real_call_on_the_line_immediately_after_a_closed_block_comment() {
    let f = files(vec![("a.ts", "/* header */ startsAt.toLocaleString();\n")]);
    let vs = UtcDatesChecker.check(&view(&f));
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn non_ui_extension_is_not_scoped_in() {
    let f = files(vec![("app.py", "x.toLocaleString()\n")]);
    assert!(!crate::arch_checker::checker_applies(&UtcDatesChecker, &f));
}

#[test]
fn vendor_and_build_output_paths_are_skipped() {
    let f = files(vec![
        ("node_modules/pkg/index.js", "startsAt.toLocaleString();\n"),
        ("apps/ui/dist/bundle.js", "startsAt.toLocaleString();\n"),
        (
            "apps/ui/.next/static/chunk.js",
            "startsAt.toLocaleString();\n",
        ),
    ]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

/// Every line here formats a number, or only reads the viewer's time zone, or names the zone
/// itself: none of them renders a date in an unstated zone.
#[test]
fn number_formatting_and_an_explicit_time_zone_are_not_reported() {
    for line in [
            "const price = total.toLocaleString('en-US', { style: 'currency', currency: 'USD' });",
            "const rate = ratio.toLocaleString(undefined, { maximumFractionDigits: 2 });",
            "const price = total.toLocaleString('de-DE', {\n  style: 'currency',\n  currency: 'EUR',\n});",
            "const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;",
            "const f = new Intl.DateTimeFormat('en-US', { dateStyle: 'medium', timeZone: zone });",
            "const f = new Intl.DateTimeFormat('en-US', { dateStyle: 'medium', timeZone });",
            "const d = new Date(x).toLocaleString('en-US', { timeZone: 'UTC' });",
            "const d = new Date(x).toLocaleDateString('en-US', { timeZone: zone, dateStyle: 'medium' });",
            "const d = new Date(x).toLocaleTimeString('en-US', { timeZone });",
        ] {
            let f = files(vec![("src/Total.tsx", line)]);
            let vs = UtcDatesChecker.check(&view(&f));
            assert!(vs.is_empty(), "{line}: {vs:#?}");
        }
}

/// The near neighbors of the lines above, which must stay reported.
#[test]
fn a_date_in_an_unstated_zone_is_still_reported() {
    for (line, at) in [
        (
            "const d = order.createdAt.toLocaleString('en-US', { dateStyle: 'medium' });",
            1,
        ),
        (
            "const d = order.createdAt.toLocaleString('en-US', options);",
            1,
        ),
        (
            "const f = new Intl.DateTimeFormat('en-US', { timeZoneName: 'short' });",
            1,
        ),
        (
            "const f = new Intl.DateTimeFormat('en-US', {\n  dateStyle: 'medium',\n});",
            1,
        ),
        (
            "const d = new Date(x).toLocaleDateString('en-US', { timeZoneName: 'short' });",
            1,
        ),
        (
            "const d = new Date(x).toLocaleTimeString('en-US', { style: 'short' });",
            1,
        ),
        // A number on the same line does not hide the date next to it.
        (
            "const s = n.toLocaleString('en', { style: 'percent' }) + d.toLocaleString();",
            1,
        ),
        // Styling around the call is not an option of the call.
        (
            "const c = <p style={{ color }}>{d.toLocaleString()}</p>;",
            1,
        ),
        // An option of the NEXT call says nothing about this one.
        (
            "d.toLocaleString();\nn.toLocaleString('en', { style: 'percent' });",
            1,
        ),
        // A parenthesis inside a string does not end or extend the call.
        ("log('(', d.toLocaleString(')'), { style: 'x' });", 1),
    ] {
        let f = files(vec![("src/Row.tsx", line)]);
        let vs = UtcDatesChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{line}: {vs:#?}");
        assert_eq!(vs[0].line, at, "{line}");
    }
}

#[test]
fn empty_file_does_not_panic() {
    let f = files(vec![("a.ts", "")]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

#[test]
fn an_unterminated_block_comment_does_not_panic() {
    let f = files(vec![(
        "a.ts",
        "/* unterminated\nstartsAt.toLocaleString();\n",
    )]);
    let _ = UtcDatesChecker.check(&view(&f));
}

#[test]
fn non_utf8_safe_binary_like_content_does_not_panic() {
    // A file whose "content" is unusual bytes-as-lossy-string; must not panic (RepoView
    // carries String, so real invalid UTF-8 never reaches here, but stress it anyway).
    let f = files(vec![(
        "a.ts",
        "\u{FFFD}\u{FFFD} weird content, no forbidden calls\n",
    )]);
    assert!(UtcDatesChecker.check(&view(&f)).is_empty());
}

/// The scan gates each checker on its interest globs: if they stopped matching, the checker
/// would silently never run on any repo.
#[test]
fn the_checker_applies_to_every_js_family_file_only() {
    for path in ["a.ts", "a.tsx", "a.js", "a.jsx"] {
        let f = files(vec![(path, "x\n")]);
        assert!(
            crate::arch_checker::checker_applies(&UtcDatesChecker, &f),
            "{path}"
        );
    }
    let f = files(vec![("a.py", "x\n")]);
    assert!(!crate::arch_checker::checker_applies(&UtcDatesChecker, &f));
}

#[test]
fn a_lone_slash_or_star_does_not_start_a_comment() {
    // A division `/` and a multiplication `*` are not comment openers; the call after
    // them on the same line must still be flagged.
    let f = files(vec![
        (
            "a.ts",
            "const avg = total / n; startsAt.toLocaleString();\n",
        ),
        ("b.ts", "const area = w *h; startsAt.toLocaleString();\n"),
    ]);
    assert_eq!(UtcDatesChecker.check(&view(&f)).len(), 2);
}
