//! The one text a Not checked row carries when a rule did not run but has findings under its id
//! that came from another check (#911, the PO ruling on PR 899).
//!
//! Such a rule is in two places, and both are true: the finding is real, so it stays in the
//! findings; the rule was not fully checked, so it stays in the Not checked list. The row says
//! why, so the reader does not take the finding as proof the rule was checked. The server writes
//! it on the ledger row and the pass disclosure; the app, the PDF and the workbook print it as
//! written, so all three read the same words.

/// How every not reviewed row starts.
pub const NOT_REVIEWED_PREFIX: &str = "Not reviewed: ";

const SINGULAR_TAIL: &str =
    " did not run. The finding under this rule came from another check, so there may be more.";
const PLURAL_TAIL: &str =
    " did not run. The findings under this rule came from other checks, so there may be more.";

/// The tail of the row once no finding is left under the rule (#937): every finding that was
/// there at the preview pass was merged into another row or ruled out by a reviewer.
const NONE_LEFT_TAIL: &str = " did not run.";

/// The row text for a rule whose `pass` did not run while `findings` findings under its id came
/// from other checks: "Not reviewed: <pass> did not run. The finding under this rule came from
/// another check, so there may be more.", or the plural form for more than one finding.
///
/// # Panics
///
/// When `findings` is zero (#937): zero findings is not this case, and no form of this sentence
/// is true of it. A caller that counts the final rows calls [`not_reviewed_row_for_final_rows`],
/// which writes [`not_reviewed_with_no_finding_left`] for zero.
pub fn not_reviewed_with_findings_from_other_checks(pass: &str, findings: usize) -> String {
    assert!(
        findings > 0,
        "the Not reviewed text for findings from another check needs a count above zero"
    );
    let tail = if findings == 1 {
        SINGULAR_TAIL
    } else {
        PLURAL_TAIL
    };
    format!("{NOT_REVIEWED_PREFIX}{pass}{tail}")
}

/// The row text for a rule whose `pass` did not run and that has no finding left under its id in
/// the final rows (#937): "Not reviewed: <pass> did not run.". It claims no finding, so it is true
/// once the findings the preview pass counted were merged away or ruled out.
pub fn not_reviewed_with_no_finding_left(pass: &str) -> String {
    format!("{NOT_REVIEWED_PREFIX}{pass}{NONE_LEFT_TAIL}")
}

/// The row text for a rule whose `pass` did not run, chosen at export from `findings`, the number
/// of findings under its id in the final rows (#937): after every merge, rule fit and reviewer
/// ruling. Zero reads [`not_reviewed_with_no_finding_left`]; one the singular and more the plural
/// of [`not_reviewed_with_findings_from_other_checks`].
pub fn not_reviewed_row_for_final_rows(pass: &str, findings: usize) -> String {
    if findings == 0 {
        not_reviewed_with_no_finding_left(pass)
    } else {
        not_reviewed_with_findings_from_other_checks(pass, findings)
    }
}

/// The pass named in any row this module writes (singular, plural or no finding left), or `None`
/// for any other text. The export reads it to write the row again from the final rows
/// ([`not_reviewed_row_for_final_rows`]), and the checks that sort a not run reason read every
/// form as a tool that did not run.
pub fn pass_of_not_reviewed_row(text: &str) -> Option<&str> {
    pass_of_not_reviewed_with_findings_from_other_checks(text).or_else(|| {
        text.strip_prefix(NOT_REVIEWED_PREFIX)?
            .strip_suffix(NONE_LEFT_TAIL)
            .filter(|pass| !pass.is_empty())
    })
}

/// Whether `text` is any row this module writes ([`pass_of_not_reviewed_row`]).
pub fn is_not_reviewed_row(text: &str) -> bool {
    pass_of_not_reviewed_row(text).is_some()
}

/// Whether `text` is a row [`not_reviewed_with_findings_from_other_checks`] wrote. Read by the
/// checks that sort a not run reason, so the text is matched where it is made.
pub fn is_not_reviewed_with_findings_from_other_checks(text: &str) -> bool {
    pass_of_not_reviewed_with_findings_from_other_checks(text).is_some()
}

/// The pass named in a row [`not_reviewed_with_findings_from_other_checks`] wrote, or `None` for
/// any other text. Lets a row that joins several repositories write the text again with the
/// findings of all of them, through the same builder.
pub fn pass_of_not_reviewed_with_findings_from_other_checks(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(NOT_REVIEWED_PREFIX)?;
    rest.strip_suffix(SINGULAR_TAIL)
        .or_else(|| rest.strip_suffix(PLURAL_TAIL))
        .filter(|pass| !pass.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_finding_reads_in_the_singular() {
        assert_eq!(
            not_reviewed_with_findings_from_other_checks("commodity taint pass", 1),
            "Not reviewed: commodity taint pass did not run. The finding under this rule came \
             from another check, so there may be more."
        );
    }

    #[test]
    fn several_findings_read_in_the_plural() {
        assert_eq!(
            not_reviewed_with_findings_from_other_checks("the eslint preview pass", 3),
            "Not reviewed: the eslint preview pass did not run. The findings under this rule \
             came from other checks, so there may be more."
        );
    }

    #[test]
    fn the_text_is_recognised_where_it_is_read() {
        for n in [1, 2] {
            let text = not_reviewed_with_findings_from_other_checks("commodity taint pass", n);
            assert!(is_not_reviewed_with_findings_from_other_checks(&text));
        }
        assert!(!is_not_reviewed_with_findings_from_other_checks(
            "commodity taint pass did not run: semgrep was never invoked"
        ));
    }

    /// #937: the builder asserts a count above zero. Zero findings is never told it has one.
    #[test]
    #[should_panic(expected = "needs a count above zero")]
    fn the_builder_refuses_a_count_of_zero() {
        let _ = not_reviewed_with_findings_from_other_checks("commodity taint pass", 0);
    }

    /// #937: the form chosen from the final rows: zero, one and more.
    #[test]
    fn the_final_rows_choose_the_form() {
        let pass = "commodity taint pass";
        assert_eq!(
            not_reviewed_row_for_final_rows(pass, 0),
            "Not reviewed: commodity taint pass did not run."
        );
        assert_eq!(
            not_reviewed_row_for_final_rows(pass, 1),
            not_reviewed_with_findings_from_other_checks(pass, 1)
        );
        assert_eq!(
            not_reviewed_row_for_final_rows(pass, 4),
            not_reviewed_with_findings_from_other_checks(pass, 2)
        );
        for n in [0, 1, 2] {
            let text = not_reviewed_row_for_final_rows(pass, n);
            assert_eq!(pass_of_not_reviewed_row(&text), Some(pass), "{text}");
            assert!(is_not_reviewed_row(&text), "{text}");
        }
        assert!(!is_not_reviewed_row(
            "commodity taint pass did not run: semgrep was never invoked"
        ));
        assert_eq!(
            pass_of_not_reviewed_row("Not reviewed:  did not run."),
            None
        );
        // The no finding form is not the findings form.
        assert!(!is_not_reviewed_with_findings_from_other_checks(
            &not_reviewed_with_no_finding_left(pass)
        ));
    }

    #[test]
    fn the_pass_is_read_back_from_the_text() {
        for n in [1, 2] {
            let text = not_reviewed_with_findings_from_other_checks("the eslint preview pass", n);
            assert_eq!(
                pass_of_not_reviewed_with_findings_from_other_checks(&text),
                Some("the eslint preview pass")
            );
        }
        assert_eq!(
            pass_of_not_reviewed_with_findings_from_other_checks("Not reviewed: did not run"),
            None
        );
    }
}
