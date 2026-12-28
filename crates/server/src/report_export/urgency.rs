//! The one order of the package (the client package's point 4): the three things, the most serious
//! problems, the Tasks, the Fix plan and the tickets all follow it.
//!
//! It is worked out from facts the rows already have, by fixed code. No model is called and no
//! severity changes. What a row is ordered by, the first that differs decides ([`Urgency`]):
//!
//! 1. its severity;
//! 2. who can use the problem ([`Audience`]): somebody who does not sign in, then any signed-in
//!    user, then not recorded, then only who has a copy of the code;
//! 3. whether the row records something an attacker needs first;
//! 4. whether the review was unsure.
//!
//! A Fix is as urgent as its most urgent problem. The Fix plan keeps its three parts First, Next
//! and Later (a reviewer can move a problem between them) and is in this order inside each; what is
//! still equal goes by the number of places, then by the first place, so the order never depends
//! on the order the rows were found in (`xlsx_export::subgroups::in_plan_order`).

use crate::onboard::Finding;

/// Who can use a problem, as far as the inspection recorded it. The first is the widest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub(crate) enum Audience {
    /// Nobody has to sign in.
    Anyone,
    /// Any signed-in user, past the border of their own account.
    SignedIn,
    /// The row says nothing about it.
    #[default]
    NotRecorded,
    /// Who has a copy of the code: a value committed to it.
    HasTheCode,
}

/// Rules whose every problem is open to somebody who does not sign in, whatever its text says.
const OPEN_TO_ANYONE: &[&str] = &[
    "SUPABASE-AUTH-EDGE-JWT-1",
    "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
    "SUPABASE-RLS-ENABLED-1",
    "SUPABASE-RLS-PERMISSIVE-TRUE-1",
    "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
];

/// Words that say so in the text of a row about security.
const ANYONE_WORDS: &[&str] = &[
    "anonymous caller",
    "anonymous user",
    "anonymous visitor",
    "anyone can call",
    "anyone can reach",
    "anyone on the internet",
    "anybody can call",
    "anybody on the internet",
    "callable by anybody",
    "callable by anyone",
    "missing authentication",
    "no authentication",
    "no login required",
    "public anon key",
    "publicly accessible",
    "publicly reachable",
    "requires no login",
    "unauthenticated",
    "without a login",
    "without any authentication",
    "without authentication",
    "without logging in",
    "without needing to log in",
    "without signing in",
];

const SIGNED_IN_WORDS: &[&str] = &[
    "any authenticated user",
    "any logged-in user",
    "any signed-in user",
];

impl Audience {
    fn of(f: &Finding) -> Self {
        let rule = crate::rule_fit::grouping_rule_id(f);
        if OPEN_TO_ANYONE.contains(&rule) || OPEN_TO_ANYONE.contains(&f.rule_id.as_str()) {
            return Self::Anyone;
        }
        // A committed secret is read by who has the code, also when its text speaks of a login.
        if crate::ai_audit::is_secret_rule(&f.rule_id) || crate::ai_audit::is_secret_rule(rule) {
            return Self::HasTheCode;
        }
        // Only a row about security says something about access: a row of a convention rule that
        // mentions an unauthenticated caller describes its context.
        if !crate::ai_audit::floor_may_apply(f) {
            return Self::NotRecorded;
        }
        let text = f.detail.to_ascii_lowercase();
        let says = |words: &[&str]| words.iter().any(|w| text.contains(w));
        if says(ANYONE_WORDS) {
            Self::Anyone
        } else if crate::ai_audit::says_across_accounts(&text) || says(SIGNED_IN_WORDS) {
            Self::SignedIn
        } else {
            Self::NotRecorded
        }
    }
}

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
            "SUPABASE-RLS-ENABLED-1",
            "The table has no row level security.",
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
            critical("SUPABASE-RLS-ENABLED-1", "x").reason(),
            "Why it stands here: its severity is critical and, as the code reads, nobody has to \
             sign in to use it."
        );
        // A row that records no caller says nothing of one.
        assert_eq!(
            critical("SYN-A-1", "x").reason(),
            "Why it stands here: its severity is critical."
        );
    }
}
