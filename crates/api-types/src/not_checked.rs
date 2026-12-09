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

/// The row text for a rule whose `pass` did not run while `findings` findings under its id came
/// from other checks: "Not reviewed: <pass> did not run. The finding under this rule came from
/// another check, so there may be more.", or the plural form for more than one finding. Zero
/// findings is not this case; it reads as the plural so the text never claims a single finding.
pub fn not_reviewed_with_findings_from_other_checks(pass: &str, findings: usize) -> String {
    let tail = if findings == 1 {
        SINGULAR_TAIL
    } else {
        PLURAL_TAIL
    };
    format!("{NOT_REVIEWED_PREFIX}{pass}{tail}")
}

/// Whether `text` is a row [`not_reviewed_with_findings_from_other_checks`] wrote. Read by the
/// checks that sort a not run reason, so the text is matched where it is made.
pub fn is_not_reviewed_with_findings_from_other_checks(text: &str) -> bool {
    text.starts_with(NOT_REVIEWED_PREFIX)
        && (text.ends_with(SINGULAR_TAIL) || text.ends_with(PLURAL_TAIL))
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
}
