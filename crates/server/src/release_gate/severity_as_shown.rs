//! The package shows the severity the reviewer saw.
//!
//! The rules' severity bounds are settled when an inspection is loaded and when the reviewer's work
//! is laid over it ([`crate::severity_bounds::settle`]), so the exporters' own bounds change
//! nothing. If one still would, the table showed the reviewer another severity than the package
//! would name. That is refused here, naming the row, instead of changed on the way out.

use super::Problem;
use crate::onboard::Finding;
use camerata_api_types::package_paths::INSPECTION_JSON;

/// One problem per row whose severity a bound of `rules` would still move.
pub(super) fn problems(
    findings: &[Finding],
    rules: Option<&camerata_rules::RuleSet>,
) -> Vec<Problem> {
    findings
        .iter()
        .filter_map(|f| {
            let shown = crate::report_export::normalize_severity(&f.severity);
            let exported = crate::severity_bounds::bounded_severity(f, rules);
            (shown != exported).then(|| {
                Problem::new(
                    INSPECTION_JSON,
                    format!("{} line {}", f.path, f.line),
                    format!(
                        "the review table shows this finding at {shown} severity and its rule \
                         would make the package say {exported}. Close the project and open it \
                         again, check the finding, then export"
                    ),
                    Some(f.rule_id.clone()),
                )
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "severity_as_shown_tests.rs"]
mod tests;
