//! What **Rescan changes** answers (`POST /api/projects/:id/repos/:repo/rescan-changes`), shared
//! by the server, the cockpit and the command line so all three say the same words (#1635).

use serde::{Deserialize, Serialize};

/// One rule that changed since the inspection and has findings in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedRule {
    pub rule_id: String,
    /// The rule's title as the inspection read it.
    pub title: String,
    /// How many of the inspection's findings name the rule.
    pub findings: usize,
}

impl ChangedRule {
    /// The rule as every screen lists it: its id, its title and how many findings name it.
    pub fn line(&self) -> String {
        let findings = if self.findings == 1 {
            "1 finding".to_string()
        } else {
            format!("{} findings", self.findings)
        };
        format!("{}: {} ({findings})", self.rule_id, self.title)
    }
}

/// The line above the list of [`RescanRules::with_findings`].
pub const CHANGED_RULES_WITH_FINDINGS: &str = "Changed rules with findings in the last inspection:";

/// The most changed rules an answer lists. A large correction of the library can change hundreds,
/// and the list stands on a small card.
pub const MOST_LISTED: usize = 10;

/// What a rescan answers when neither the code nor the rules the inspection ran with changed.
pub const NOTHING_CHANGED: &str = "Nothing changed since the inspected commit.";

/// What a rescan has to say about the rules. Absent from an answer when no rule the inspection ran
/// with has changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RescanRules {
    /// `false` when the inspection's record of its rules could not be read, so nothing could be
    /// compared: `changed` is then 0 and means nothing.
    pub compared: bool,
    /// How many of the rules the inspection ran with have changed.
    pub changed: usize,
    /// The changed rules that have findings in the inspection, most findings first.
    /// At most [`MOST_LISTED`].
    pub with_findings: Vec<ChangedRule>,
    /// How many more changed rules have findings than `with_findings` lists.
    #[serde(default)]
    pub more_with_findings: usize,
    /// The sentence every screen shows, word for word.
    pub message: String,
}

impl RescanRules {
    /// The line under a list that does not name every changed rule with findings.
    pub fn more_line(&self) -> Option<String> {
        match self.more_with_findings {
            0 => None,
            1 => Some("1 more changed rule has findings.".to_string()),
            n => Some(format!("{n} more changed rules have findings.")),
        }
    }
}

/// The answer of a rescan that was not refused. Exactly one of these holds: `nothing_changed`,
/// `job_id` (a rescan started) or neither (the code is the same and `rules` says why that is not
/// the whole answer; nothing was started).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RescanResponse {
    pub ok: bool,
    #[serde(default)]
    pub nothing_changed: bool,
    #[serde(default)]
    pub rules: Option<RescanRules>,
    #[serde(default)]
    pub job_id: Option<String>,
    #[serde(default)]
    pub changed_files: Option<u64>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_rule_reads_as_its_id_its_title_and_its_findings() {
        let mut rule = ChangedRule {
            rule_id: "MADE-UP-1".to_string(),
            title: "A made up rule".to_string(),
            findings: 1,
        };
        assert_eq!(rule.line(), "MADE-UP-1: A made up rule (1 finding)");
        rule.findings = 3;
        assert_eq!(rule.line(), "MADE-UP-1: A made up rule (3 findings)");
    }

    /// An answer from before the rules were compared still reads.
    #[test]
    fn an_answer_with_no_rules_reads() {
        let answer: RescanResponse =
            serde_json::from_str(r#"{"ok":true,"nothing_changed":true}"#).unwrap();
        assert!(answer.nothing_changed);
        assert_eq!(answer.rules, None);
        assert_eq!(answer.job_id, None);
    }
}
