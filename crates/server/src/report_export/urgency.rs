//! The one order of the package (the client package's point 4): the three things, the most serious
//! problems, the Tasks, the Fix plan and the tickets all follow it.
//!
//! It is worked out from facts the rows already have, by fixed code. No model is called and no
//! severity changes. The Fix plan has three parts, First, Next and Later, and a reviewer can move a
//! problem between them, so the part goes first. Inside a part the first of these that differs
//! decides ([`Urgency`]):
//!
//! 1. the severity;
//! 2. who can use the problem ([`Audience`]): somebody who does not sign in, then any signed-in
//!    user, then not recorded, then only who has a copy of the code;
//! 3. whether the row records something an attacker needs first;
//! 4. whether the review was unsure.
//!
//! A Fix is as urgent as its most urgent problem. What is still equal goes by the number of places,
//! then by the first place, so the order never depends on the order the rows were found in
//! (`xlsx_export::subgroups::in_plan_order`).

use crate::onboard::Finding;

pub(crate) use super::who_can_use::Audience;

/// How urgent one problem is: the smaller, the earlier. The fields are compared in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub(crate) struct Urgency {
    severity: u8,
    audience: Audience,
    has_a_condition: bool,
    unsure: bool,
}

impl Urgency {
    /// Of the row `f` at the severity the package prints it at.
    pub(crate) fn of(f: &Finding, severity: &str) -> Self {
        Self {
            audience: Audience::of(f),
            has_a_condition: super::finding_precondition_count(f) > 0,
            unsure: super::finding_confidence_rank(f) > 0,
            ..Self::of_severity(severity)
        }
    }

    /// Of a row that is known by its severity only: an advisory on a dependency.
    pub(crate) fn of_severity(severity: &str) -> Self {
        Self {
            severity: super::severity_rank(&severity.to_ascii_lowercase()),
            ..Self::default()
        }
    }

    /// Who can use it.
    pub(crate) fn audience(self) -> Audience {
        self.audience
    }

    /// Why the problem stands where it does, for the client. It says what the code shows and never
    /// that something was tried.
    pub(crate) fn reason(self) -> String {
        let severity = match self.severity {
            0 => "critical",
            1 => "high",
            2 => "medium",
            _ => "low",
        };
        let audience = match self.audience {
            Audience::Anyone => " and, as the code reads, nobody has to sign in to use it",
            Audience::SignedIn => {
                " and, as the code reads, any signed-in user can use it beyond their own account"
            }
            // Many problems are about no caller at all, so nothing is said of one.
            Audience::NotRecorded => "",
            Audience::HasTheCode => " and whoever has a copy of the code can use it",
        };
        let mut text = format!("Why it stands here: its severity is {severity}{audience}.");
        if self.has_a_condition {
            text.push_str(" Something else has to be true first, as its text says.");
        }
        if self.unsure {
            text.push_str(" The review was not sure of it.");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(rule: &str, detail: &str) -> Finding {
        Finding {
            rule_id: rule.to_string(),
            detail: detail.to_string(),
            ..Finding::default()
        }
    }

    fn critical(rule: &str, detail: &str) -> Urgency {
        Urgency::of(&row(rule, detail), "critical")
    }

    #[test]
    fn what_anybody_can_use_comes_before_what_needs_the_code() {
        let injection = critical(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "The search is callable by anybody and builds SQL from its input.",
        );
        let table = critical(
            "SUPABASE-AUTH-EDGE-JWT-1",
            "The function does not check the token.",
        );
        let own_data = critical("AI-ACCESS", "The invoice reads another user's data.");
        let unknown = critical(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "The report builds SQL from text.",
        );
        let password = critical(
            "SEC-NO-HARDCODED-SECRETS-1",
            "The database password is in the code: unauthenticated access to every row.",
        );
        assert_eq!(injection, table);
        let mut all = vec![password, unknown, own_data, table];
        all.sort();
        assert_eq!(all, vec![table, own_data, unknown, password]);
    }

    #[test]
    fn severity_goes_first_and_a_condition_and_a_doubt_go_last() {
        let open = "Unauthenticated callers can write.";
        let high = Urgency::of(&row("AI-ACCESS", open), "high");
        let plain = critical("AI-ACCESS", "The amount is trusted.");
        assert!(plain < high);
        let on_condition = critical(
            "AI-ACCESS",
            "The amount is trusted, only if the flag is on.",
        );
        assert!(plain < on_condition);
        let unsure = Urgency::of(
            &Finding {
                needs_review: true,
                ..row("AI-ACCESS", "The amount is trusted.")
            },
            "critical",
        );
        assert!(plain < unsure && unsure < on_condition);
    }

    #[test]
    fn a_reason_says_what_the_code_shows() {
        assert_eq!(
            critical("SUPABASE-AUTH-EDGE-JWT-1", "x").reason(),
            "Why it stands here: its severity is critical and, as the code reads, nobody has to \
             sign in to use it."
        );
        let said = |finding: Finding, severity: &str| Urgency::of(&finding, severity).reason();
        assert_eq!(
            said(
                row(
                    "AI-ACCESS",
                    "The amount is trusted, only if the flag is on."
                ),
                "medium"
            ),
            "Why it stands here: its severity is medium. Something else has to be true first, as \
             its text says."
        );
        let unsure = Finding {
            needs_review: true,
            ..row("AI-ACCESS", "The amount is trusted.")
        };
        assert_eq!(
            said(unsure, "high"),
            "Why it stands here: its severity is high. The review was not sure of it."
        );
        // A row that records no caller says nothing of one.
        assert_eq!(
            critical("SYN-A-1", "x").reason(),
            "Why it stands here: its severity is critical."
        );
    }
}
