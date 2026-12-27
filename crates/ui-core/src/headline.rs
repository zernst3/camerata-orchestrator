//! The counts in the line at the top of the results: how many findings there are, how many are
//! enforced and how many really carry a baseline entry or a waiver.

use crate::triage::FindingView;

/// Every finding is in exactly one of `enforced`, `preview` and `suppressed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeadlineCounts {
    pub total: usize,
    /// Critical and high together, so a critical is never missing from the line.
    pub high: usize,
    pub enforced: usize,
    /// Found by a rule that is not enforced until it is wired into CI. Nobody waived these: they
    /// are open findings like any other.
    pub preview: usize,
    /// Baseline debt, inline waivers and self-references.
    pub suppressed: usize,
    /// Rows of the review that the inspection did not report: the reviewer's own findings, and
    /// rows that the review set apart.
    pub added: usize,
}

impl HeadlineCounts {
    /// With the rows the table has (`rows`, and `high` of them critical or high): the line and the
    /// table say one number, and what the review added is named, so that the parts still make up
    /// the whole.
    pub fn with_table(self, rows: usize, high: usize) -> Self {
        Self {
            total: rows,
            high,
            added: rows.saturating_sub(self.total),
            ..self
        }
    }
}

pub fn headline_counts(findings: &[FindingView]) -> HeadlineCounts {
    let mut counts = HeadlineCounts {
        total: findings.len(),
        ..HeadlineCounts::default()
    };
    for f in findings {
        counts.high += usize::from(matches!(f.severity.as_str(), "critical" | "high"));
        let bucket = match (f.status.as_str(), f.preview) {
            ("active", false) => &mut counts.enforced,
            ("active", true) => &mut counts.preview,
            _ => &mut counts.suppressed,
        };
        *bucket += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(severity: &str, status: &str, preview: bool) -> FindingView {
        serde_json::from_value(serde_json::json!({
            "repo": "me/api", "path": "src/a.rs", "line": 1, "rule_id": "R-A",
            "severity": severity, "snippet": "s", "detail": "d", "status": status,
            "preview": preview, "kind": "defect"
        }))
        .expect("fixture")
    }

    #[test]
    fn a_preview_finding_is_not_counted_as_suppressed() {
        let counts = headline_counts(&[
            finding("critical", "active", false),
            finding("high", "active", true),
            finding("medium", "active", true),
            finding("low", "carried-baseline", false),
            finding("low", "waived-inline", true),
        ]);
        assert_eq!(
            counts,
            HeadlineCounts {
                total: 5,
                high: 2,
                enforced: 1,
                preview: 2,
                suppressed: 2,
                added: 0,
            }
        );
    }

    #[test]
    fn the_line_says_the_number_of_the_table_and_names_what_the_review_added() {
        let counts = headline_counts(&[
            finding("high", "active", false),
            finding("low", "active", true),
        ])
        .with_table(3, 2);
        assert_eq!((counts.total, counts.high, counts.added), (3, 2, 1));
        assert_eq!(
            counts.enforced + counts.preview + counts.suppressed + counts.added,
            counts.total
        );
    }
}
