//! What a change is said to cost, in one place (the client package's point 2).
//!
//! **A Fix has one estimate.** A Fix is one shared change: its places have one cause and are closed
//! together, so its estimate is one band of hours and never "per place" and never the band times
//! the places. The band is that of the size most of its problems have, and the biggest of them
//! when it closes several rules (`xlsx_export::subgroups`). Every surface prints the band in the
//! words of [`words`]: the three things, the most serious problems, the Fix plan, the tickets, and
//! the `est_hours` of each problem, which is the estimate of the Fix the problem belongs to.
//!
//! **A sum is over Fixes.** A Task, "all critical work" and "everything marked First" add up the
//! bands of their Fixes, each once ([`Total`]). A Fix with no estimate is left out of the sum and
//! named beside it, so a total never looks complete when it is not.

use serde::Serialize;

use super::classification::effort_hours_bounds;
use super::counts_prose::noun;

/// How many Fixes with no estimate a total names; the rest are counted.
const NAMED: usize = 5;

/// The estimate of a Fix whose size is `effort`, as every surface prints it.
pub(crate) fn words(effort: &str) -> String {
    effort_hours_bounds(Some(effort)).1
}

/// The hours of an estimate read back from its words: the numbers beside `est_hours` in the
/// machine files. `None` for a text that states no band.
pub(crate) fn hours_of_words(text: &str) -> Option<(u32, u32)> {
    ["low", "medium", "high"]
        .into_iter()
        .map(|effort| effort_hours_bounds(Some(effort)))
        .find(|(_, words)| words == text)
        .and_then(|(hours, _)| hours)
}

/// The sum of the estimates of several Fixes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Total {
    /// The hours of the estimated Fixes together; both 0 when none is estimated.
    pub hours_min: u32,
    pub hours_max: u32,
    /// How many Fixes the hours are for.
    pub fixes_estimated: usize,
    /// The names of the Fixes with no estimate. They are in no number.
    pub not_estimated: Vec<String>,
}

impl Total {
    /// Of the Fixes `(name, hours)`.
    pub(crate) fn of(fixes: impl IntoIterator<Item = (String, Option<(u32, u32)>)>) -> Self {
        let mut total = Self::default();
        for (name, hours) in fixes {
            match hours {
                Some((low, high)) => {
                    total.hours_min += low;
                    total.hours_max += high;
                    total.fixes_estimated += 1;
                }
                // A reviewer may have named the Fix, and the line prints as plain text.
                None => {
                    let name = crate::client_text::without_code_marks(&name).into_owned();
                    total.not_estimated.push(name);
                }
            }
        }
        total
    }

    /// The total as a sentence about `what` ("All critical work"); empty when it has no Fix.
    pub(crate) fn sentence(&self, what: &str) -> String {
        let missing = self.not_estimated.len();
        let names = {
            let mut shown = self
                .not_estimated
                .iter()
                .take(NAMED)
                .map(|n| n.trim_end_matches('.').to_string())
                .collect::<Vec<_>>()
                .join("; ");
            if missing > NAMED {
                shown.push_str(&format!("; and {} more on the Fix plan", missing - NAMED));
            }
            shown
        };
        match (self.fixes_estimated, missing) {
            (0, 0) => String::new(),
            (0, _) => format!(
                "{what}: {} with no estimate yet: {names}.",
                noun(missing, "fix", "fixes")
            ),
            (n, _) => {
                let mut text = format!(
                    "{what}: roughly {} to {} hours for {}.",
                    self.hours_min,
                    self.hours_max,
                    noun(n, "fix", "fixes")
                );
                if missing > 0 {
                    text.push_str(&format!(
                        " Not in this total, because {} no estimate yet: {names}.",
                        if missing == 1 { "it has" } else { "they have" }
                    ));
                }
                text
            }
        }
    }
}

/// The two totals of the package.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WorkEstimate {
    /// Every critical Fix of the Fix plan.
    pub critical: Total,
    /// Every Fix marked First, whatever its severity.
    pub first: Total,
}

/// One Fix of the plan as the totals see it: `(critical, first, name, hours)`.
pub(crate) type PlannedFix = (bool, bool, String, Option<(u32, u32)>);

impl WorkEstimate {
    /// Of the Fixes of the plan.
    pub(crate) fn of(plan: &[PlannedFix]) -> Self {
        let sum = |which: fn(&PlannedFix) -> bool| {
            Total::of(
                plan.iter()
                    .filter(|f| which(f))
                    .map(|(_, _, name, hours)| (name.clone(), *hours)),
            )
        };
        Self {
            critical: sum(|f| f.0),
            first: sum(|f| f.1),
        }
    }

    /// The sentences the PDF and Start here print, without the empty ones.
    pub fn lines(&self) -> Vec<String> {
        [
            self.critical.sentence("All critical work"),
            self.first.sentence("Everything marked First"),
        ]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_band_read_back_as_its_hours() {
        for (effort, hours) in [("low", (2, 4)), ("medium", (8, 16)), ("high", (24, 40))] {
            assert_eq!(hours_of_words(&words(effort)), Some(hours));
        }
        assert_eq!(hours_of_words(&words("")), None);
        assert_eq!(hours_of_words("2 to 4 hours per place"), None);
    }

    #[test]
    fn a_total_names_what_it_leaves_out() {
        let fix = |name: &str, effort: &str| (name.to_string(), hours_of_words(&words(effort)));
        let total = Total::of([fix("A", "low"), fix("B", "medium"), fix("C.", "")]);
        assert_eq!(
            total.sentence("All critical work"),
            "All critical work: roughly 10 to 20 hours for 2 fixes. Not in this total, because \
             it has no estimate yet: C."
        );
        assert_eq!(
            Total::of([fix("C", ""), fix("D", "")]).sentence("All critical work"),
            "All critical work: 2 fixes with no estimate yet: C; D."
        );
        assert_eq!(Total::default().sentence("All critical work"), "");
        // A reviewer may name a Fix with code in it. The line is plain text.
        assert_eq!(
            Total::of([fix("Return `Order[]`", "")]).not_estimated,
            ["Return Order[]"]
        );
        let many = Total::of((0..7).map(|i| fix(&format!("F{i}"), "")));
        assert!(many
            .sentence("X")
            .ends_with("F4; and 2 more on the Fix plan."));
    }
}
