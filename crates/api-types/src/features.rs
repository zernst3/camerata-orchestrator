//! The parts of Camerata that the operator switches on or off.
//!
//! One name per part, shared by the server (which refuses the part's addresses), the app (which
//! hides its controls) and the command line. All are OFF by default but the ones of
//! [`Feature::is_on_by_default`], and are switched by the environment only:
//! `CAMERATA_FEATURE_<NAME>=true`. The exact value `true` means on, any other value means off.

/// The one sentence a switched-off part answers with.
pub const SWITCHED_OFF_SENTENCE: &str = "This part of Camerata is switched off in this version.";

/// A part with a switch of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feature {
    /// Units of work, issues, agent runs that write code, remediation runs.
    GovernedDevelopment,
    /// The design canvas.
    DesignCanvas,
    /// Routines, their escalations and their scheduler.
    Routines,
    /// Scheduled inspections.
    ScheduledInspections,
    /// A new app from a template.
    CreateApp,
    /// Commit, branch, cherry-pick, push and pull requests from the app.
    RepoGitWrites,
    /// Writing rules into a repository.
    EmitRulesToRepos,
    /// The advisory extra security report.
    DeepSecurityReview,
    /// The guided walkthrough.
    Walkthrough,
    /// Rule updates and drift.
    RuleUpdates,
    /// Setting up checks in a repository's CI.
    CiGateSetup,
    /// The comparison of the calls an app makes with the addresses its server answers (#1776).
    CompareAppAndServer,
    /// The comparison of the queries an app makes with its database schema (#1776).
    CompareAppAndDatabase,
    /// The comparison of the messages that are sent with the code that receives them (#1808).
    CompareMessages,
    /// The comparison of the settings the code reads with those its example file names (#1808).
    CompareSettings,
    /// The comparison of the addresses that schedules call with the routes (#1808).
    CompareSchedules,
    /// The comparison of what a model is told about a tool with the code that runs it (#1808).
    CompareAiTools,
    /// The count of the cookies and the browser storage that have only one end (#1808).
    CountStoredData,
    /// The step that follows the open questions of an inspection to the code that supplies the value.
    TraceOpenQuestions,
    /// The text of its own that each place of a problem gets from the finding agent.
    TextPerPlace,
    /// The rules of the languages of [`crate::parked_languages`] in inspections.
    ParkedLanguages,
    /// The inspection of changed code: the reviewer reads a chosen list of files (#264).
    InspectChangedCode,
    /// The inspection after the fixes: what was delivered is kept, and every fix gets a status
    /// (#394).
    InspectionAfterFixes,
}

impl Feature {
    /// Every part.
    pub const ALL: [Feature; 23] = [
        Feature::GovernedDevelopment,
        Feature::DesignCanvas,
        Feature::Routines,
        Feature::ScheduledInspections,
        Feature::CreateApp,
        Feature::RepoGitWrites,
        Feature::EmitRulesToRepos,
        Feature::DeepSecurityReview,
        Feature::Walkthrough,
        Feature::RuleUpdates,
        Feature::CiGateSetup,
        Feature::CompareAppAndServer,
        Feature::CompareAppAndDatabase,
        Feature::CompareMessages,
        Feature::CompareSettings,
        Feature::CompareSchedules,
        Feature::CompareAiTools,
        Feature::CountStoredData,
        Feature::TraceOpenQuestions,
        Feature::TextPerPlace,
        Feature::ParkedLanguages,
        Feature::InspectChangedCode,
        Feature::InspectionAfterFixes,
    ];

    /// The flag's name, as `GET /api/feature-flags` reports it.
    pub fn name(self) -> &'static str {
        match self {
            Feature::GovernedDevelopment => "governed_development",
            Feature::DesignCanvas => "design_canvas",
            Feature::Routines => "routines",
            Feature::ScheduledInspections => "scheduled_inspections",
            Feature::CreateApp => "create_app",
            Feature::RepoGitWrites => "repo_git_writes",
            Feature::EmitRulesToRepos => "emit_rules_to_repos",
            Feature::DeepSecurityReview => "deep_security_review",
            Feature::Walkthrough => "walkthrough",
            Feature::RuleUpdates => "rule_updates",
            Feature::CiGateSetup => "ci_gate_setup",
            Feature::CompareAppAndServer => "compare_app_and_server",
            Feature::CompareAppAndDatabase => "compare_app_and_database",
            Feature::CompareMessages => "compare_messages",
            Feature::CompareSettings => "compare_settings",
            Feature::CompareSchedules => "compare_schedules",
            Feature::CompareAiTools => "compare_ai_tools",
            Feature::CountStoredData => "count_stored_data",
            Feature::TraceOpenQuestions => "trace_open_questions",
            Feature::TextPerPlace => "text_per_place",
            Feature::ParkedLanguages => "parked_languages",
            Feature::InspectChangedCode => "inspect_changed_code",
            Feature::InspectionAfterFixes => "inspection_after_fixes",
        }
    }

    /// Whether the part is a step of an inspection and nothing a user opens: a comparison of two
    /// ends of an app, the tracing of its open questions, a text for each place of a problem, the
    /// rules of the parked languages, or an inspection that no screen offers yet.
    pub fn is_step_of_an_inspection(self) -> bool {
        matches!(
            self,
            Feature::CompareAppAndServer
                | Feature::CompareAppAndDatabase
                | Feature::CompareMessages
                | Feature::CompareSettings
                | Feature::CompareSchedules
                | Feature::CompareAiTools
                | Feature::CountStoredData
                | Feature::TraceOpenQuestions
                | Feature::TextPerPlace
                | Feature::ParkedLanguages
                | Feature::InspectChangedCode
                | Feature::InspectionAfterFixes
        )
    }

    /// Whether the part is on while its variable is not set: the comparison of an app with its
    /// server alone.
    pub fn is_on_by_default(self) -> bool {
        matches!(self, Feature::CompareAppAndServer)
    }

    /// The environment variable that switches the part on or off.
    pub fn env_var(self) -> String {
        format!("CAMERATA_FEATURE_{}", self.name().to_uppercase())
    }

    /// Whether the part is on: the exact value `true` and nothing else, and without a value what
    /// it is by default. So a value nobody can read never switches a part on.
    pub fn on_in_environment(self) -> bool {
        match std::env::var_os(self.env_var()) {
            Some(value) => value == "true",
            None => self.is_on_by_default(),
        }
    }
}

/// Whether a proposed rule is the integration contract the engine writes for a set of
/// repositories. It is checked by governed development's gate, so it is proposed only while that
/// part is on. The library has a rule with the same id for one repository; that one stays.
pub fn is_proposed_integration_contract(rule_id: &str, scope: &str) -> bool {
    rule_id == INTEGRATION_CONTRACT_RULE_ID && scope == "cross-repo"
}

/// The id of [`is_proposed_integration_contract`].
pub const INTEGRATION_CONTRACT_RULE_ID: &str = "INTEGRATION-API-CONTRACT-1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_contract_for_a_set_of_repositories_is_the_engines_proposal() {
        let id = INTEGRATION_CONTRACT_RULE_ID;
        assert!(is_proposed_integration_contract(id, "cross-repo"));
        assert!(!is_proposed_integration_contract(id, "repo-local"));
        assert!(!is_proposed_integration_contract("OTHER-1", "cross-repo"));
    }
}
