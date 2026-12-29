//! One severity for a whole group: what the form shows before it is saved, and the request.
//!
//! It covers the rows a group decision covers (`batch::batch_plan`), with two differences. A row
//! the reviewer decided keeps its decision and gets the severity. A row whose severity a person
//! already set keeps that one, is named, and is taken along with one press. The server checks the
//! same things again on the rows as they are then (`edits::group_severity` there).

use std::collections::BTreeSet;

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::edits::{EditField, GroupSeverityReq, SeveritySeen};
use camerata_api_types::review_view::{HoldReason, SeverityTogetherView, SiteRow};

use super::batch::covers_needing_decision;
use super::views::ViewState;
use super::{is_outlier, thousands};

/// One row of the group, as the form names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeverityRow {
    pub key: String,
    /// `path:line`.
    pub place: String,
    pub headline: String,
    /// The severity the row has now.
    pub severity: String,
    /// The severity edit the row shows (its id), blank for none.
    pub edit: String,
}

impl SeverityRow {
    fn of(row: &SiteRow) -> Self {
        let own = row.edits.iter().rev();
        let own = own.filter(|e| e.field == EditField::Severity && !e.stale);
        Self {
            key: row.site_key.clone(),
            place: format!("{}:{}", row.path, row.line),
            headline: row.headline.clone(),
            severity: row.severity.trim().to_ascii_lowercase(),
            edit: own.map(|e| e.id.clone()).next().unwrap_or_default(),
        }
    }
}

/// Why a row of the group is not covered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// The release gate holds it for something a severity does not answer.
    Held(HoldReason),
    Merged,
    /// An outlier the reviewer did not tick.
    Outlier,
    /// Critical, high or unsure, and an outlier of its group.
    MajorOutlier,
    /// Critical, high or unsure, in a rule or an area.
    Major,
    /// It is under another button of the page.
    AnotherList,
}

impl LeftOut {
    pub fn words(self) -> String {
        match self {
            Self::Held(why) => format!("it is held: {}", why.phrase()),
            Self::Merged => "it is merged into another row".to_string(),
            Self::Outlier => "it is an outlier. Tick it to take it along".to_string(),
            Self::MajorOutlier => {
                "it is critical, high or unsure and an outlier. Change it on the row".to_string()
            }
            Self::Major => {
                "it is critical, high or unsure. Change it on the row or in its own group"
                    .to_string()
            }
            Self::AnotherList => "it is on another list of this page".to_string(),
        }
    }
}

/// What one severity for `node` would cover.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeverityPlan {
    pub node: String,
    /// The rows it covers, in the group's order.
    pub rows: Vec<SeverityRow>,
    /// Rows whose severity a person set already: they keep it unless the reviewer says otherwise.
    pub own: Vec<SeverityRow>,
    pub left_out: Vec<(SeverityRow, LeftOut)>,
}

/// The plan over `rows` (every row of the node, not only the ones on screen), with the outliers
/// the reviewer ticked, in the list `view` is on.
pub fn severity_plan(
    node: &str,
    rows: &[SiteRow],
    ticked: &BTreeSet<String>,
    view: &ViewState,
) -> SeverityPlan {
    let covers = covers_needing_decision(node);
    let mut plan = SeverityPlan {
        node: node.to_string(),
        ..SeverityPlan::default()
    };
    for row in rows {
        let named = SeverityRow::of(row);
        let decision = row.decision.as_ref().map(|d| &d.state);
        let major = row.needs_own_decision || row.held.is_some_and(HoldReason::needs_own_decision);
        let why = if let Some(why) = row.held.filter(|why| !why.needs_own_decision()) {
            Some(LeftOut::Held(why))
        } else if matches!(decision, Some(DecisionState::MergedInto(_))) {
            Some(LeftOut::Merged)
        } else if major && !covers {
            Some(LeftOut::Major)
        } else if major && is_outlier(row) {
            Some(LeftOut::MajorOutlier)
        } else if is_outlier(row) && !ticked.contains(&row.site_key) {
            Some(LeftOut::Outlier)
        } else if !view.is_over(row) {
            Some(LeftOut::AnotherList)
        } else {
            None
        };
        match why {
            Some(why) => plan.left_out.push((named, why)),
            None if !named.edit.is_empty() => plan.own.push(named),
            None => plan.rows.push(named),
        }
    }
    plan
}

/// The severities the form offers for `node`. A rule or an area never makes a row critical or
/// high: a severity a person set counts as their decision, and such a row is decided by name or in
/// its own group.
pub fn severities_for(node: &str) -> Vec<&'static str> {
    crate::edits::SEVERITIES
        .iter()
        .copied()
        .filter(|s| covers_needing_decision(node) || !matches!(*s, "critical" | "high"))
        .collect()
}

/// The form of one group. It is open while the page holds one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeverityForm {
    pub plan: SeverityPlan,
    /// Blank until the reviewer chose one.
    pub severity: String,
    /// The rows with a severity of their own are taken along.
    pub with_own: bool,
    pub reason: String,
    pub error: Option<String>,
}

impl SeverityForm {
    pub fn new(plan: SeverityPlan) -> Self {
        Self {
            plan,
            severity: String::new(),
            with_own: false,
            reason: String::new(),
            error: None,
        }
    }

    /// Nothing is typed or chosen, so closing it loses nothing.
    pub fn is_untouched(&self) -> bool {
        self.severity.is_empty() && !self.with_own && self.reason.trim().is_empty()
    }

    /// The rows it covers now.
    pub fn covered(&self) -> impl Iterator<Item = &SeverityRow> {
        let own = self.plan.own.iter().filter(|_| self.with_own);
        self.plan.rows.iter().chain(own)
    }

    /// The covered rows that would change.
    pub fn changing(&self) -> Vec<&SeverityRow> {
        if self.severity.is_empty() {
            return Vec::new();
        }
        self.covered()
            .filter(|r| r.severity != self.severity)
            .collect()
    }

    /// `3 high to medium, 1 low to medium, 1 is medium already.`
    pub fn counts(&self) -> String {
        if self.covered().next().is_none() {
            return "There is no row here that it covers.".to_string();
        }
        if self.severity.is_empty() {
            let n = self.covered().count();
            return format!(
                "It covers {} {}. Choose the severity.",
                thousands(n),
                rows_word(n)
            );
        }
        let changing = self.changing();
        let mut parts: Vec<String> = Vec::new();
        for from in ["critical", "high", "medium", "low", "info"] {
            let n = changing.iter().filter(|r| r.severity == from).count();
            if n > 0 {
                parts.push(format!("{} {from} to {}", thousands(n), self.severity));
            }
        }
        let already = self.covered().count() - changing.len();
        if already > 0 {
            let is = if already == 1 { "is" } else { "are" };
            let n = thousands(already);
            parts.push(format!("{n} {is} {} already", self.severity));
        }
        format!("{}.", parts.join(", "))
    }

    /// `2 rows have a severity a person set. They keep it.`; `None` without one.
    pub fn own_sentence(&self) -> Option<String> {
        let n = self.plan.own.len();
        if n == 0 {
            return None;
        }
        let (have, keep) = match (n, self.with_own) {
            (1, false) => ("has", "It keeps it."),
            (1, true) => ("has", "It is changed too."),
            (_, false) => ("have", "They keep it."),
            (_, true) => ("have", "They are changed too."),
        };
        let row = rows_word(n);
        Some(format!(
            "{} {row} {have} a severity that a person set. {keep}",
            thousands(n)
        ))
    }

    /// The request, or what is still missing.
    pub fn request(&self, run_id: &str) -> Result<GroupSeverityReq, SeverityRefusal> {
        if self.severity.is_empty() {
            return Err(SeverityRefusal::NoSeverity);
        }
        let changing = self.changing();
        if changing.is_empty() {
            return Err(SeverityRefusal::NothingChanges);
        }
        if self.reason.trim().is_empty() {
            return Err(SeverityRefusal::ReasonRequired);
        }
        Ok(GroupSeverityReq {
            node: self.plan.node.clone(),
            severity: self.severity.clone(),
            reason: self.reason.trim().to_string(),
            by: String::new(),
            run_id: run_id.to_string(),
            rows: changing
                .into_iter()
                .map(|r| SeveritySeen {
                    key: r.key.clone(),
                    severity: r.severity.clone(),
                    edit: r.edit.clone(),
                })
                .collect(),
        })
    }
}

fn rows_word(n: usize) -> &'static str {
    if n == 1 {
        "row"
    } else {
        "rows"
    }
}

/// Why nothing was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeverityRefusal {
    NoSeverity,
    NothingChanges,
    ReasonRequired,
}

impl SeverityRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoSeverity => "Choose the severity first.",
            Self::NothingChanges => "Every row it covers has that severity already.",
            Self::ReasonRequired => {
                "A severity needs a reason. The client reads it beside each row."
            }
        }
    }
}

/// `12 rows had their severity set together: medium.`
pub fn set_together_sentence(set: &SeverityTogetherView) -> String {
    format!(
        "{} {} had {} severity set together: {}.",
        thousands(set.rows),
        rows_word(set.rows),
        if set.rows == 1 { "its" } else { "their" },
        set.severity
    )
}

/// The bar after it was saved: `3 rows set to medium.`
pub fn saved_message(changed: usize, severity: &str) -> String {
    let (n, rows) = (thousands(changed), rows_word(changed));
    format!("{n} {rows} set to {severity}.")
}

#[cfg(test)]
mod tests;
