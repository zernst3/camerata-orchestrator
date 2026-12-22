//! `UtcDatesChecker`: LEXICAL (comment-aware, not a bare regex) detection of the universal
//! `UI-UTC-DATES-1` rule — Pass 4a "Group A" (no AST, no new dependencies). See
//! `docs/design/2026-07-27_ast-extractor-layer.md` §4 Group A and
//! `crates/rules/principles/ui/ui-utc-dates-1.toml`.
//!
//! # What this checks
//!
//! The rule's own `qualifies` names the exact forbidden call shapes: `toLocaleString(`,
//! `toLocaleDateString(`, `Intl.DateTimeFormat(` without a resolved `timeZone` (the design
//! table adds `toLocaleTimeString(` to the same family). A call to any of these in feature
//! code should instead go through the project's single centralized date-rendering helper.
//!
//! A date that a React effect puts into state is NOT reported either (#1707, A13): the rule accepts
//! "render dates client-side via post-mount effect", and there the viewer's own zone is meant. It
//! is told by the syntax tree: the call stands in the argument of a state setter, inside an effect.
//!
//! Three shapes are NOT reported, because none renders a date in an unstated zone:
//! - `toLocaleString(` with a number-only option such as `style` or `maximumFractionDigits`: it
//!   formats a number;
//! - `Intl.DateTimeFormat(` with a `timeZone` option;
//! - `Intl.DateTimeFormat().resolvedOptions()`, which only reads the viewer's own zone.
//!
//! # Why every finding here is `needs-review`, not a hard verdict
//!
//! The production design (`.camerata/architecture.toml`'s `[helpers].date_helper`, §3 of the
//! design doc) exempts the helper FILE ITSELF from this scan — otherwise the helper's own
//! legitimate call to `Intl.DateTimeFormat` would self-flag. That config loader is
//! explicitly OUT of scope for this pass (gated on Zach's D1 confirm). Without it, this
//! checker cannot tell "a random feature file calling the platform API directly" from "the
//! project's own date helper doing exactly its job" — so every finding is demoted to
//! `needs-review` via the existing `[needs review: ...]` message-suffix convention
//! (`ui_core::rules::split_needs_review`), the SAME mechanism the UI already renders for
//! calibration-flagged findings. This requires no changes to `Finding`, the adapter, or the
//! report/template/serializer.

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use crate::state_shape_checker::values_set_in_effects;

pub const RULE_UI_UTC_DATES: &str = "UI-UTC-DATES-1";

const RULE_IDS: &[&str] = &[RULE_UI_UTC_DATES];

/// Options only NUMBER formatting takes. `Number.prototype.toLocaleString` shares its name with
/// the date method, so a call that passes one of these formats a number, not a date.
const NUMBER_OPTIONS: &[&str] = &[
    "style",
    "currency",
    "minimumFractionDigits",
    "maximumFractionDigits",
    "minimumIntegerDigits",
    "minimumSignificantDigits",
    "maximumSignificantDigits",
    "useGrouping",
    "notation",
];

/// How many lines a call's argument list may span before it is treated as unreadable.
const MAX_CALL_LINES: usize = 20;

const INTEREST_GLOBS: &[&str] = &["**/*.ts", "**/*.tsx", "**/*.js", "**/*.jsx"];

/// The forbidden call-shape substrings, per the rule TOML + the design table. Order doesn't
/// matter; a line is flagged on the FIRST one it contains (one violation per line is enough
/// to surface it for review).
const FORBIDDEN_CALLS: &[&str] = &[
    "toLocaleString(",
    "toLocaleDateString(",
    "toLocaleTimeString(",
    "Intl.DateTimeFormat(",
];

/// Path fragments that mark generated/vendor/build output this checker should never scan —
/// findings there are noise, not actionable feature code. Not expressed as a NEGATIVE glob
/// (the seam's `interest_globs` has no exclusion syntax), so filtered here instead.
const SKIP_PATH_FRAGMENTS: &[&str] = &["node_modules/", "/dist/", "/build/", "/.next/", ".min.js"];

pub struct UtcDatesChecker;

impl ArchChecker for UtcDatesChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        repo.files
            .iter()
            .filter(|(path, _)| crate::arch_checker::matches_any_glob(INTEREST_GLOBS, path))
            .filter(|(path, _)| !SKIP_PATH_FRAGMENTS.iter().any(|frag| path.contains(frag)))
            .flat_map(|(path, content)| violations_in_file(path, content))
            .collect()
    }
}

/// Scan one file's lines for a forbidden call OUTSIDE a `//` line comment or a `/* ... */`
/// block comment. Deliberately does not attempt string-literal awareness (a call name
/// appearing inside a string is a vanishingly rare false-positive shape compared to the
/// comment case, and string-literal tracking without a real lexer risks worse mistakes on
/// escaped quotes) — this mirrors the discipline `architectural::strip_line_comment` already
/// established for the handler-no-db proof checker, extended with block-comment tracking.
fn violations_in_file(path: &str, content: &str) -> Vec<ArchViolation> {
    let mut violations = Vec::new();
    let mut in_block_comment = false;
    let mut lines: Vec<String> = Vec::new();
    for raw_line in content.lines() {
        let (code, next_in_block) = strip_comments(raw_line, in_block_comment);
        in_block_comment = next_in_block;
        lines.push(code);
    }

    // The tree is read only for a file that holds one of the calls.
    let filled_in_later = if lines
        .iter()
        .any(|l| FORBIDDEN_CALLS.iter().any(|c| l.contains(c)))
    {
        values_set_in_effects(path, content)
    } else {
        Vec::new()
    };
    let is_filled_in_later = |row: usize, column: usize| {
        let at = (row, column);
        filled_in_later.iter().any(|r| {
            let (start, end) = (r.start_point, r.end_point);
            (start.row, start.column) <= at && at < (end.row, end.column)
        })
    };

    for (idx, code) in lines.iter().enumerate() {
        let line_no = idx + 1;

        for call in FORBIDDEN_CALLS {
            let reported = code.match_indices(call).any(|(at, _)| {
                let after_open = &code[at + call.len()..];
                !renders_no_unstated_zone(call, after_open, &lines[idx + 1..])
                    && !is_filled_in_later(idx, at)
            });
            if reported {
                violations.push(ArchViolation {
                    grade: ViolationGrade::Defect,
                    rule_id: RULE_UI_UTC_DATES.to_string(),
                    file: path.to_string(),
                    line: line_no,
                    object: Some((*call).trim_end_matches('(').to_string()),
                    severity: SEVERITY_MEDIUM,
                    message: format!(
                        "Direct call to `{}` in feature code — dates should render through this project's \
                         single centralized date-rendering helper (store UTC, render in the viewer's local \
                         timezone), not via inline platform locale formatting, so a future timezone/locale \
                         policy change is one edit instead of many (UI-UTC-DATES-1). [needs review: no \
                         .camerata/architecture.toml `[helpers].date_helper` is configured yet, so this \
                         checker cannot tell this call site apart from the project's own date helper doing \
                         its job — confirm this file is feature code, not the helper itself, before treating \
                         it as a violation]",
                        call.trim_end_matches('(')
                    ),
                });
                break; // one violation per line is enough to flag it
            }
        }
    }

    violations
}

/// True when this one call cannot render a date in an unstated time zone (the three shapes in the
/// module doc). `after_open` is the rest of the line after the call's `(`, `following` the lines
/// below it. An argument list that cannot be read to its end is never exempt.
fn renders_no_unstated_zone(call: &str, after_open: &str, following: &[String]) -> bool {
    let Some((args, rest)) = call_arguments(after_open, following) else {
        return false;
    };
    match call {
        "toLocaleString(" => NUMBER_OPTIONS.iter().any(|o| names_option(&args, o)),
        "Intl.DateTimeFormat(" => {
            names_option(&args, "timeZone") || rest.trim_start().starts_with(".resolvedOptions(")
        }
        _ => false,
    }
}

/// The text between a call's parentheses and what follows its `)` on that line. String contents
/// are dropped, so a bracket or an option name inside a string counts for nothing. `None` when the
/// call does not close within [`MAX_CALL_LINES`].
fn call_arguments(after_open: &str, following: &[String]) -> Option<(String, String)> {
    let mut args = String::new();
    let mut depth = 1usize;
    let mut quote: Option<char> = None;
    let lines = std::iter::once(after_open).chain(following.iter().map(String::as_str));
    for line in lines.take(MAX_CALL_LINES) {
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match (quote, c) {
                (Some(_), '\\') => {
                    chars.next();
                }
                (Some(q), _) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '\'' | '"' | '`') => quote = Some(c),
                (None, '(') => {
                    depth += 1;
                    args.push(c);
                }
                (None, ')') => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((args, chars.collect()));
                    }
                    args.push(c);
                }
                (None, _) => args.push(c),
            }
        }
        args.push('\n');
    }
    None
}

/// Whether `args` holds the option `name` as an object key: `name:`, or the shorthand `name` that
/// ends at `,` or `}`. A longer name (`timeZoneName`) and a property read (`x.style`) do not count.
fn names_option(args: &str, name: &str) -> bool {
    args.match_indices(name).any(|(at, _)| {
        let before = args[..at].trim_end().chars().next_back();
        let after = args[at + name.len()..].trim_start().chars().next();
        matches!(before, Some('{' | ',')) && matches!(after, Some(':' | ',' | '}'))
    })
}

/// Blank out a trailing `//` line comment and any `/* ... */` block-comment span from `line`,
/// tracking whether the line ENDS still inside an unterminated block comment (carried by the
/// caller as `in_block_comment` for the next line). Never panics on malformed input (an
/// unterminated `/*` with no matching `*/` anywhere in the file just suppresses the rest of
/// the file from scanning — a false negative, never a false positive or a crash).
fn strip_comments(line: &str, mut in_block_comment: bool) -> (String, bool) {
    // Operate over `char`s (not bytes) so a multi-byte UTF-8 character in the line (a
    // non-ASCII string literal, an emoji in a comment, ...) can never land us on a
    // non-char-boundary byte index — the panic risk a raw-byte/`str` slice mix would carry.
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        if in_block_comment {
            // Blanks of the same width, so a column still fits the original line.
            out.extend(std::iter::repeat_n(' ', chars[i].len_utf8()));
            if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                in_block_comment = false;
                out.push(' ');
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            break; // rest of the line is a line comment
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            in_block_comment = true;
            out.push_str("  ");
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, in_block_comment)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
        RepoView {
            spec: "test/repo",
            files,
        }
    }

    fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
        pairs
            .into_iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    #[test]
    fn flags_to_locale_string_and_marks_needs_review() {
        let f = files(vec![(
            "src/components/OrderRow.tsx",
            "const label = order.createdAt.toLocaleString();\n",
        )]);
        let vs = UtcDatesChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_UI_UTC_DATES);
        assert_eq!(vs[0].line, 1);
        assert!(vs[0].message.contains("[needs review"), "{}", vs[0].message);
    }

    fn lines_reported(path: &str, source: &str) -> Vec<usize> {
        let f = files(vec![(path, source)]);
        let found = UtcDatesChecker.check(&view(&f));
        found.iter().map(|v| v.line).collect()
    }

    /// #1707, A13: the rule accepts a date that the browser fills in after the page has loaded, so
    /// its check stays silent there.
    #[test]
    fn a_date_that_an_effect_puts_into_state_is_an_accepted_way() {
        let direct = "import { useEffect, useState } from 'react';\n\
            export function At({ iso }) {\n\
              const [label, setLabel] = useState('');\n\
              useEffect(() => {\n\
                setLabel(new Date(iso).toLocaleString());\n\
              }, [iso]);\n\
              return <time>{label}</time>;\n\
            }\n";
        assert_eq!(lines_reported("a.jsx", direct), Vec::<usize>::new());
        let namespaced = "import * as React from 'react';\n\
            export function At({ iso }) {\n\
              const [label, setLabel] = React.useState('');\n\
              React.useEffect(() => { setLabel(new Intl.DateTimeFormat('de').format(new Date(iso))); }, [iso]);\n\
              return <time>{label}</time>;\n\
            }\n";
        assert_eq!(lines_reported("a.jsx", namespaced), Vec::<usize>::new());
    }

    /// Everything beside that one way is still reported: a date rendered in place, an effect that
    /// writes somewhere else, a setter called outside an effect and an effect that is not React's.
    #[test]
    fn a_date_outside_the_accepted_way_is_still_reported() {
        let source = "import { useEffect, useState } from 'react';\n\
            export function At({ iso }) {\n\
              const [label, setLabel] = useState('');\n\
              useEffect(() => { setLabel(new Date(iso).toLocaleString()); }, [iso]);\n\
              useEffect(() => { document.title = new Date(iso).toLocaleString(); }, [iso]);\n\
              const again = () => setLabel(new Date(iso).toLocaleTimeString());\n\
              return <time onClick={again}>{label} {new Date(iso).toLocaleString()}</time>;\n\
            }\n";
        assert_eq!(lines_reported("a.jsx", source), vec![5, 6, 7]);
        let own_hook = "import { useEffect } from './hooks';\n\
            import { useState } from 'react';\n\
            export function At({ iso }) {\n\
              const [label, setLabel] = useState('');\n\
              useEffect(() => { setLabel(new Date(iso).toLocaleString()); }, [iso]);\n\
              return <time>{label}</time>;\n\
            }\n";
        assert_eq!(lines_reported("a.jsx", own_hook), vec![5]);
    }

    /// A comment with wide characters before the call moves no column.
    #[test]
    fn a_comment_before_the_call_does_not_hide_or_uncover_it() {
        let source = "import { useEffect, useState } from 'react';\n\
            export function At({ iso }) {\n\
              const [label, setLabel] = useState('');\n\
              useEffect(() => { /* f\u{fc}r \u{1f553} */ setLabel(new Date(iso).toLocaleString()); }, [iso]);\n\
              return <time>{/* \u{fc} */ label}{new Date(iso).toLocaleString()}</time>;\n\
            }\n";
        assert_eq!(lines_reported("a.jsx", source), vec![5]);
    }

    /// Two calls on one line, one of them in the accepted way: the other one is reported.
    #[test]
    fn the_accepted_way_hides_no_other_call_on_its_line() {
        let source = "import { useEffect, useState } from 'react';\n\
            export function At({ iso }) {\n\
              const [label, setLabel] = useState('');\n\
              useEffect(() => { setLabel(new Date(iso).toLocaleString()); }, [iso]); const now = new Date(iso).toLocaleString();\n\
              return <time>{label}{now}</time>;\n\
            }\n";
        assert_eq!(lines_reported("a.jsx", source), vec![4]);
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
        let f = files(vec![("a.ts", "/* header */ x.toLocaleString();\n")]);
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
            ("node_modules/pkg/index.js", "x.toLocaleString();\n"),
            ("apps/ui/dist/bundle.js", "x.toLocaleString();\n"),
            ("apps/ui/.next/static/chunk.js", "x.toLocaleString();\n"),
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
            // An unfinished call is reported, not guessed at.
            ("d.toLocaleString('en', { style: 'percent'", 1),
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
    fn unterminated_block_comment_does_not_panic_and_suppresses_rest_of_file() {
        // Malformed input: `/*` with no matching `*/` anywhere. Must not panic; the false
        // negative (missing the real call after it) is the accepted failure mode.
        let f = files(vec![("a.ts", "/* unterminated\nx.toLocaleString();\n")]);
        let vs = UtcDatesChecker.check(&view(&f));
        assert!(
            vs.is_empty(),
            "unterminated block comment suppresses the rest of the file: {vs:#?}"
        );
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
            ("a.ts", "const avg = total / n; x.toLocaleString();\n"),
            ("b.ts", "const area = w *h; x.toLocaleString();\n"),
        ]);
        assert_eq!(UtcDatesChecker.check(&view(&f)).len(), 2);
    }
}
