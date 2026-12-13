//! The due soon report for framework mappings and registry entries (#921).
//!
//! A `[[frameworks]]` mapping whose `confirmed` date is older than its window fails the build
//! ([`super::rules_with_stale_framework_refs`]). That gate trips on a calendar day with no code
//! change, on every open branch at once, so this report lists what will trip it before it does:
//! every mapping and every registry entry inside its warning lead, with the day it passes its
//! window. `camerata corpus check` prints it under the domain freshness report.
//!
//! The arithmetic is the gate's, so the two can never disagree:
//!
//! - A mapping is aged against the window and lead `CORPUS_FRESHNESS.toml` sets for its rule's
//!   top level domain ([`CorpusFreshness::threshold_for`] and [`CorpusFreshness::lead_for`]).
//! - A registry entry has no domain, so it is aged against the default `warn_after_days` and
//!   `warn_lead_days`. No build gate reads a registry entry's age: the report is where it shows.
//! - `age` is today minus `confirmed` in days. Past the window is `age > window`, exactly the
//!   gate's condition, so the first day past it is `confirmed + window + 1`. Due soon is
//!   `0 <= window - age <= lead`, as for a domain ([`CorpusFreshness::due_soon`]).
//!
//! An item whose date cannot be aged (a mapping's `confirmed` that is not a real date or is in
//! the future, a registry entry with no `confirmed` or one in the future) is listed on its own,
//! so the report never says "nothing due" about an item it could not age. A bad mapping date
//! also fails [`super::rules_with_invalid_framework_refs`].
//!
//! Pure: `today` is passed in, nothing reads a clock or a file.

use crate::{days_from_civil, parse_ymd, CorpusFreshness, RuleSet};

use super::FrameworkRegistry;

/// What a [`FrameworkDue`] line is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameworkDueSubject {
    /// A `[[frameworks]]` mapping on a rule. A mapping past its window fails the build.
    Mapping {
        /// The rule's id.
        rule_id: String,
        /// The mapping's position in the rule's `[[frameworks]]` list, from 0.
        index: usize,
        /// The mapping's framework id.
        framework: String,
        /// The mapping's reference.
        reference: String,
    },
    /// An entry in `FRAMEWORKS.toml`. No build gate reads its age.
    Registry {
        /// The entry's framework id.
        framework: String,
    },
}

impl FrameworkDueSubject {
    /// The item as the report names it: a mapping the way the build gates name it
    /// (`"<rule id>: [[frameworks]][<i>] \"<reference>\" of \"<framework>\""`), a registry entry
    /// by its table (`"FRAMEWORKS.toml [frameworks.<id>]"`).
    pub fn id(&self) -> String {
        match self {
            Self::Mapping {
                rule_id,
                index,
                framework,
                reference,
            } => format!("{rule_id}: [[frameworks]][{index}] {reference:?} of {framework:?}"),
            Self::Registry { framework } => format!("FRAMEWORKS.toml [frameworks.{framework}]"),
        }
    }

    /// Whether this is a rule's mapping (which the build gate fails when stale).
    pub fn is_mapping(&self) -> bool {
        matches!(self, Self::Mapping { .. })
    }
}

/// One mapping or registry entry past its window or inside its warning lead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkDue {
    /// What it is.
    pub subject: FrameworkDueSubject,
    /// Its `confirmed` date, as written.
    pub confirmed: String,
    /// Days from `confirmed` to today.
    pub age_days: i64,
    /// The window it is aged against.
    pub window_days: u64,
    /// `window - age`: 0 is the last day inside the window, a negative number is that many days
    /// past it (a mapping's build gate is failing).
    pub days_remaining: i64,
    /// The first day past the window, `YYYY-MM-DD` (`confirmed + window + 1`). For a mapping, the
    /// day the build gate starts to fail.
    pub past_window_on: String,
}

/// An item the report could not age, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkNotAged {
    /// What it is.
    pub subject: FrameworkDueSubject,
    /// Why it was not aged, as a sentence fragment (`"confirmed \"someday\" is not a real
    /// YYYY-MM-DD date"`).
    pub reason: String,
}

/// The due soon report: every mapping and registry entry past its window, inside its warning
/// lead or impossible to age. Built by [`framework_due_report`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkDueReport {
    /// Past the window, most overdue first.
    pub overdue: Vec<FrameworkDue>,
    /// Inside the warning lead and not past the window, least time left first.
    pub due_soon: Vec<FrameworkDue>,
    /// Items with no date the report can age, in id order.
    pub not_aged: Vec<FrameworkNotAged>,
    /// The default warning lead, for the "nothing due" line.
    pub lead_days: u64,
}

impl FrameworkDueReport {
    /// Whether there is nothing to list.
    pub fn is_empty(&self) -> bool {
        self.overdue.is_empty() && self.due_soon.is_empty() && self.not_aged.is_empty()
    }
}

/// `YYYY-MM-DD` for a day count from 1970-01-01, the inverse of [`days_from_civil`] (Howard
/// Hinnant's `civil_from_days`). Pure.
pub(crate) fn civil_from_days(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11], March is 0
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Where one confirmed date stands as of `today_days`.
enum Standing {
    Overdue(FrameworkDue),
    DueSoon(FrameworkDue),
    Fresh,
    NotAged(String),
}

/// Age one `confirmed` date against `window` and `lead`.
fn standing(
    subject: FrameworkDueSubject,
    confirmed: &str,
    window: u64,
    lead: u64,
    today_days: i64,
) -> Standing {
    let Some((y, m, d)) = parse_ymd(confirmed) else {
        return Standing::NotAged(format!(
            "confirmed {confirmed:?} is not a real YYYY-MM-DD date"
        ));
    };
    let confirmed_days = days_from_civil(y, m, d);
    let age_days = today_days - confirmed_days;
    if age_days < 0 {
        return Standing::NotAged(format!(
            "confirmed {confirmed:?} is in the future (today is {})",
            civil_from_days(today_days)
        ));
    }
    let days_remaining = window as i64 - age_days;
    let due = FrameworkDue {
        subject,
        confirmed: confirmed.to_string(),
        age_days,
        window_days: window,
        days_remaining,
        past_window_on: civil_from_days(confirmed_days + window as i64 + 1),
    };
    if days_remaining < 0 {
        Standing::Overdue(due)
    } else if days_remaining <= lead as i64 {
        Standing::DueSoon(due)
    } else {
        Standing::Fresh
    }
}

/// THE DUE SOON REPORT (#921). Every `[[frameworks]]` mapping in `set` and every entry of
/// `registry`, aged as of `today` against `freshness` (see the module doc for the windows), in
/// three groups: past the window, inside the warning lead and impossible to age.
///
/// A mapping is in `overdue` exactly when [`super::rules_with_stale_framework_refs`] reports it,
/// so the report never contradicts the gate.
pub fn framework_due_report(
    set: &RuleSet,
    registry: &FrameworkRegistry,
    freshness: &CorpusFreshness,
    today: (i64, u32, u32),
) -> FrameworkDueReport {
    let today_days = days_from_civil(today.0, today.1, today.2);
    let mut report = FrameworkDueReport {
        overdue: Vec::new(),
        due_soon: Vec::new(),
        not_aged: Vec::new(),
        lead_days: freshness.warn_lead_days,
    };
    let mut place = |subject: FrameworkDueSubject, confirmed: Option<&str>, window, lead| {
        let Some(confirmed) = confirmed else {
            report.not_aged.push(FrameworkNotAged {
                subject,
                reason: "has no confirmed date".to_string(),
            });
            return;
        };
        match standing(subject.clone(), confirmed, window, lead, today_days) {
            Standing::Overdue(due) => report.overdue.push(due),
            Standing::DueSoon(due) => report.due_soon.push(due),
            Standing::Fresh => {}
            Standing::NotAged(reason) => report.not_aged.push(FrameworkNotAged { subject, reason }),
        }
    };

    for rule in set.iter() {
        let domain = rule.domain.split(':').next().unwrap_or(&rule.domain);
        let window = freshness.threshold_for(domain);
        let lead = freshness.lead_for(domain);
        for (index, m) in rule.frameworks.iter().enumerate() {
            let subject = FrameworkDueSubject::Mapping {
                rule_id: rule.id.0.clone(),
                index,
                framework: m.framework.clone(),
                reference: m.reference.clone(),
            };
            place(subject, Some(&m.confirmed), window, lead);
        }
    }
    for id in registry.ids() {
        let Some(entry) = registry.get(id) else {
            continue;
        };
        let subject = FrameworkDueSubject::Registry {
            framework: entry.id.clone(),
        };
        place(
            subject,
            entry.confirmed.as_deref(),
            freshness.warn_after_days,
            freshness.warn_lead_days,
        );
    }

    report.overdue.sort_by(|a, b| {
        a.days_remaining
            .cmp(&b.days_remaining)
            .then_with(|| a.subject.id().cmp(&b.subject.id()))
    });
    report.due_soon.sort_by(|a, b| {
        a.days_remaining
            .cmp(&b.days_remaining)
            .then_with(|| a.subject.id().cmp(&b.subject.id()))
    });
    report.not_aged.sort_by_key(|n| n.subject.id());
    report
}

/// What happens on the day past the window, for a line.
fn consequence(subject: &FrameworkDueSubject) -> &'static str {
    if subject.is_mapping() {
        "the build gate fails"
    } else {
        "it is past its window"
    }
}

/// The report as operator text: up to three labelled groups under `FRAMEWORK MAPPINGS AND
/// REGISTRY:`, or `None` when there is nothing to list (the caller prints its own "nothing due"
/// line, which knows whether every rule file loaded). Operator-only, like the domain nag.
pub fn format_framework_due(report: &FrameworkDueReport) -> Option<String> {
    if report.is_empty() {
        return None;
    }
    let mut lines = vec!["FRAMEWORK MAPPINGS AND REGISTRY:".to_string()];
    if !report.overdue.is_empty() {
        lines.push("OVERDUE (past the window; a mapping here fails the build):".to_string());
        for o in &report.overdue {
            let past = -o.days_remaining;
            let days = if past == 1 { "day" } else { "days" };
            lines.push(format!(
                "  {}: confirmed {} ({} days ago, window {}). Past it by {past} {days}; {} \
                 since {}. Check it against the publisher's page and update confirmed.",
                o.subject.id(),
                o.confirmed,
                o.age_days,
                o.window_days,
                consequence(&o.subject),
                o.past_window_on
            ));
        }
    }
    if !report.due_soon.is_empty() {
        lines.push("DUE SOON (confirm again before the window passes):".to_string());
        for d in &report.due_soon {
            let due = match d.days_remaining {
                0 => "Due today".to_string(),
                1 => "Due in 1 day".to_string(),
                n => format!("Due in {n} days"),
            };
            lines.push(format!(
                "  {}: confirmed {} ({} days ago, window {}). {due}; {} on {}.",
                d.subject.id(),
                d.confirmed,
                d.age_days,
                d.window_days,
                consequence(&d.subject),
                d.past_window_on
            ));
        }
    }
    if !report.not_aged.is_empty() {
        lines.push("NOT AGED (no usable confirmed date):".to_string());
        for n in &report.not_aged {
            lines.push(format!("  {}: {}.", n.subject.id(), n.reason));
        }
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_days_inverts_days_from_civil() {
        for (y, m, d) in [
            (1970, 1, 1),
            (1969, 12, 31),
            (2000, 2, 29),
            (2026, 12, 31),
            (2027, 1, 1),
            (2028, 2, 29),
            (2100, 3, 1),
            // Before year 0 the era division rounds the other way (the `z < 0` branch).
            (-1, 12, 31),
            (-400, 3, 1),
            (-401, 2, 28),
        ] {
            assert_eq!(
                civil_from_days(days_from_civil(y, m, d)),
                format!("{y:04}-{m:02}-{d:02}")
            );
        }
    }
}
