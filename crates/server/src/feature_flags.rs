//! Feature flags for the Camerata server.
//!
//! A `FeatureFlags` struct with two kinds of flag.
//!
//! **Parts with a switch in the environment** (one per [`Feature`]): `governed_development`,
//! `design_canvas`, `routines`, `scheduled_inspections`, `create_app`, `repo_git_writes`,
//! `emit_rules_to_repos`, `deep_security_review`, `walkthrough`, `rule_updates`,
//! `ci_gate_setup`, `compare_app_and_server`, `compare_app_and_database`, `compare_messages`,
//! `compare_settings`, `compare_schedules`, `compare_ai_tools`, `count_stored_data`,
//! `trace_open_questions`, `text_per_place`, `parked_languages`, `inspect_changed_code` and
//! `inspection_after_fixes`. Each is switched on by
//! `CAMERATA_FEATURE_<NAME>=true` in the environment and
//! by nothing else: the config file is read from the folder the app was started in, which can be
//! an inspected repository, and a repository must never switch a part on. All are off by default but
//! `compare_app_and_server` ([`Feature::is_on_by_default`]). An unknown or broken value means off, a
//! missing one means the default. What "off" does is in [`crate::feature_gate`]. `parked_languages` has no
//! address of its own: it holds the .NET, Go, Java, Ruby and Rust rules back in inspections
//! ([`camerata_api_types::parked_languages`]), and one language alone is switched on by
//! `CAMERATA_FEATURE_PARKED_LANGUAGES_<NAME>=true`.
//!
//! **The older flags** (`soc2`, `model_prompt_redaction`) default to `true`; they are OFF only
//! when explicitly set to `false`. The sources below are theirs.
//!
//! # Sources (priority order, highest wins)
//!
//! 1. **Env overrides** — `CAMERATA_FEATURE_<UPPER_NAME>=false` disables the
//!    named flag. Only `false` is acted on; any other value (including absent)
//!    leaves the flag at its configured/default value.
//! 2. **Config file** — `.camerata/features.toml` (relative to the process
//!    CWD) or the `feature_flags` section of the data-dir `settings.json`.
//!    Both follow the same TOML shape: a flat table of `flag_name = false`.
//! 3. **Default** — `true`. A feature absent from all sources is ON.
//!
//! # Shipped flags
//!
//! - `soc2` (`CAMERATA_FEATURE_SOC2`) — The SOC-2 gap-analysis lens in the
//!   deep audit tier (`run_deep_tier`). Shipped **disabled** (written as
//!   `soc2 = false` in `.camerata/features.toml`). The code that runs the
//!   lens is retained; only the runtime execution is gated. Disable, do NOT
//!   remove the SOC-2 code.
//!
//! - `model_prompt_redaction` (`CAMERATA_FEATURE_MODEL_PROMPT_REDACTION`) — Redact secret
//!   values from everything sent to any model (`onboard::redact::files_for_model` for the scan's
//!   files, and the `camerata_llm::model_input` chokepoint for every request, the chat
//!   assistant's included). ON by
//!   default; operator-only, no UI. **Environment variable ONLY**: no config file can turn it
//!   off, because the file would sit in (or be resolved against) a client repository, and a
//!   client repo must never decide that its own code reaches a model unredacted. Turning it OFF
//!   prints a warning on the CLI's stderr and logs one on every call. See
//!   docs/design/2026-10-23_secret-redaction-and-release-gate.md.
//!
//! # Adding a new flag
//!
//! 1. A part with a switch: add it to [`Feature`], add a field with
//!    `#[serde(default, skip_deserializing)]`, and give its routes to it in
//!    [`crate::feature_gate::ROUTE_TABLE`].
//! 2. A flag that is on by default: a field with `#[serde(default = "default_true")]` and an arm
//!    in [`FeatureFlags::apply_env_overrides`].
//! 3. Document it in this module comment.

pub use camerata_api_types::features::Feature;
pub use camerata_api_types::parked_languages::LanguageParking;
use serde::{Deserialize, Serialize};

/// serde default helper — returns `true`, which is the absence-default for
/// every flag in this struct.
fn default_true() -> bool {
    true
}

// The switch itself lives with the chokepoint it controls (`camerata_secrets::model_input`,
// re-exported by `camerata_llm::model_input`): one definition for the transports, the agent
// drivers and this server. These names keep resolving here for the binaries and the tests.
pub use camerata_llm::model_input::{
    model_prompt_redaction_enabled, pin_operator_redaction_setting, MODEL_PROMPT_REDACTION_ENV,
};

/// The operator-facing warning when redaction is switched OFF, or `None` when it is on. The CLI
/// prints it on stderr at startup.
pub fn redaction_disabled_warning() -> Option<String> {
    (!model_prompt_redaction_enabled()).then(|| {
        format!(
            "WARNING: model-prompt redaction is OFF ({MODEL_PROMPT_REDACTION_ENV}=false). \
             Raw client code, secret values included, will be sent to the model."
        )
    })
}

/// All runtime feature flags. The parts named by [`Feature`] default to off and are switched on
/// by the environment only; the older flags default to on.
///
/// # Serialisation
///
/// The struct serialises cleanly to/from TOML and JSON. When written to
/// `.camerata/features.toml` a flag set to `false` appears as `soc2 = false`;
/// absent flags remain `true`. When exposed over `GET /api/feature-flags` the
/// same JSON shape is returned so the UI can render banners / gate controls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureFlags {
    /// The SOC-2 gap-analysis lens in `run_deep_tier`. When `false`, the SOC-2
    /// lens is SKIPPED in the deep audit (the deep-security + threat-model
    /// lenses still run; the report is valid with an empty `soc2_gaps` field).
    /// Shipped disabled; set to `true` in `.camerata/features.toml` to enable.
    #[serde(default = "default_true")]
    pub soc2: bool,
    /// Redact secret values from the code before it is sent to ANY model (the audit passes, the
    /// fix-specific pass, the deep tier, the clone judge): `sb_secret_…WvXy (51 chars)` instead
    /// of the key, line numbers unchanged. ON by default (owner decision, 2026-10-22: "redact
    /// BEFORE any code is sent to a model"). Operator-only: no UI affordance. When `false`,
    /// `onboard::redact::files_for_model` sends raw code and logs a warning once per call.
    /// Set from the ENVIRONMENT only (`skip_deserializing`: a config file cannot touch it).
    #[serde(default = "default_true", skip_deserializing)]
    pub model_prompt_redaction: bool,
    /// [`Feature::GovernedDevelopment`].
    #[serde(default, skip_deserializing)]
    pub governed_development: bool,
    /// [`Feature::DesignCanvas`].
    #[serde(default, skip_deserializing)]
    pub design_canvas: bool,
    /// [`Feature::Routines`].
    #[serde(default, skip_deserializing)]
    pub routines: bool,
    /// [`Feature::ScheduledInspections`].
    #[serde(default, skip_deserializing)]
    pub scheduled_inspections: bool,
    /// [`Feature::CreateApp`].
    #[serde(default, skip_deserializing)]
    pub create_app: bool,
    /// [`Feature::RepoGitWrites`].
    #[serde(default, skip_deserializing)]
    pub repo_git_writes: bool,
    /// [`Feature::EmitRulesToRepos`].
    #[serde(default, skip_deserializing)]
    pub emit_rules_to_repos: bool,
    /// [`Feature::DeepSecurityReview`].
    #[serde(default, skip_deserializing)]
    pub deep_security_review: bool,
    /// [`Feature::Walkthrough`].
    #[serde(default, skip_deserializing)]
    pub walkthrough: bool,
    /// [`Feature::RuleUpdates`].
    #[serde(default, skip_deserializing)]
    pub rule_updates: bool,
    /// [`Feature::CiGateSetup`].
    #[serde(default, skip_deserializing)]
    pub ci_gate_setup: bool,
    /// [`Feature::CompareAppAndServer`]. On by default.
    #[serde(default = "default_true", skip_deserializing)]
    pub compare_app_and_server: bool,
    /// [`Feature::CompareAppAndDatabase`].
    #[serde(default, skip_deserializing)]
    pub compare_app_and_database: bool,
    /// [`Feature::CompareMessages`].
    #[serde(default, skip_deserializing)]
    pub compare_messages: bool,
    /// [`Feature::CompareSettings`].
    #[serde(default, skip_deserializing)]
    pub compare_settings: bool,
    /// [`Feature::CompareSchedules`].
    #[serde(default, skip_deserializing)]
    pub compare_schedules: bool,
    /// [`Feature::CompareAiTools`].
    #[serde(default, skip_deserializing)]
    pub compare_ai_tools: bool,
    /// [`Feature::CountStoredData`].
    #[serde(default, skip_deserializing)]
    pub count_stored_data: bool,
    /// [`Feature::TraceOpenQuestions`].
    #[serde(default, skip_deserializing)]
    pub trace_open_questions: bool,
    /// [`Feature::TextPerPlace`].
    #[serde(default, skip_deserializing)]
    pub text_per_place: bool,
    /// [`Feature::ParkedLanguages`].
    #[serde(default, skip_deserializing)]
    pub parked_languages: bool,
    /// [`Feature::InspectChangedCode`].
    #[serde(default, skip_deserializing)]
    pub inspect_changed_code: bool,
    /// [`Feature::InspectionAfterFixes`].
    #[serde(default, skip_deserializing)]
    pub inspection_after_fixes: bool,
    /// The languages switched on one by one, by their rule library folder, while
    /// `parked_languages` is off.
    #[serde(default, skip_deserializing)]
    pub rule_languages_on: Vec<&'static str>,
}

impl Default for FeatureFlags {
    /// The older flags on, every [`Feature`] as it is without its variable.
    fn default() -> Self {
        Self {
            soc2: true,
            model_prompt_redaction: true,
            governed_development: false,
            design_canvas: false,
            routines: false,
            scheduled_inspections: false,
            create_app: false,
            repo_git_writes: false,
            emit_rules_to_repos: false,
            deep_security_review: false,
            walkthrough: false,
            rule_updates: false,
            ci_gate_setup: false,
            compare_app_and_server: true,
            compare_app_and_database: false,
            compare_messages: false,
            compare_settings: false,
            compare_schedules: false,
            compare_ai_tools: false,
            count_stored_data: false,
            trace_open_questions: false,
            text_per_place: false,
            parked_languages: false,
            inspect_changed_code: false,
            inspection_after_fixes: false,
            rule_languages_on: Vec::new(),
        }
    }
}

impl FeatureFlags {
    /// Every part switched on. For tests of the parts that are off by default.
    pub fn all_on() -> Self {
        let mut flags = Self::default();
        for feature in Feature::ALL {
            flags.set(feature, true);
        }
        flags
    }

    /// Whether `feature` is switched on.
    pub fn is_on(&self, feature: Feature) -> bool {
        match feature {
            Feature::GovernedDevelopment => self.governed_development,
            Feature::DesignCanvas => self.design_canvas,
            Feature::Routines => self.routines,
            Feature::ScheduledInspections => self.scheduled_inspections,
            Feature::CreateApp => self.create_app,
            Feature::RepoGitWrites => self.repo_git_writes,
            Feature::EmitRulesToRepos => self.emit_rules_to_repos,
            Feature::DeepSecurityReview => self.deep_security_review,
            Feature::Walkthrough => self.walkthrough,
            Feature::RuleUpdates => self.rule_updates,
            Feature::CiGateSetup => self.ci_gate_setup,
            Feature::CompareAppAndServer => self.compare_app_and_server,
            Feature::CompareAppAndDatabase => self.compare_app_and_database,
            Feature::CompareMessages => self.compare_messages,
            Feature::CompareSettings => self.compare_settings,
            Feature::CompareSchedules => self.compare_schedules,
            Feature::CompareAiTools => self.compare_ai_tools,
            Feature::CountStoredData => self.count_stored_data,
            Feature::TraceOpenQuestions => self.trace_open_questions,
            Feature::TextPerPlace => self.text_per_place,
            Feature::ParkedLanguages => self.parked_languages,
            Feature::InspectChangedCode => self.inspect_changed_code,
            Feature::InspectionAfterFixes => self.inspection_after_fixes,
        }
    }

    /// The languages whose own rules an inspection leaves out.
    pub fn language_parking(&self) -> LanguageParking {
        if self.parked_languages {
            LanguageParking::none()
        } else {
            LanguageParking::all_but(&self.rule_languages_on)
        }
    }

    /// Switch `feature` on or off.
    pub fn set(&mut self, feature: Feature, on: bool) {
        match feature {
            Feature::GovernedDevelopment => self.governed_development = on,
            Feature::DesignCanvas => self.design_canvas = on,
            Feature::Routines => self.routines = on,
            Feature::ScheduledInspections => self.scheduled_inspections = on,
            Feature::CreateApp => self.create_app = on,
            Feature::RepoGitWrites => self.repo_git_writes = on,
            Feature::EmitRulesToRepos => self.emit_rules_to_repos = on,
            Feature::DeepSecurityReview => self.deep_security_review = on,
            Feature::Walkthrough => self.walkthrough = on,
            Feature::RuleUpdates => self.rule_updates = on,
            Feature::CiGateSetup => self.ci_gate_setup = on,
            Feature::CompareAppAndServer => self.compare_app_and_server = on,
            Feature::CompareAppAndDatabase => self.compare_app_and_database = on,
            Feature::CompareMessages => self.compare_messages = on,
            Feature::CompareSettings => self.compare_settings = on,
            Feature::CompareSchedules => self.compare_schedules = on,
            Feature::CompareAiTools => self.compare_ai_tools = on,
            Feature::CountStoredData => self.count_stored_data = on,
            Feature::TraceOpenQuestions => self.trace_open_questions = on,
            Feature::TextPerPlace => self.text_per_place = on,
            Feature::ParkedLanguages => self.parked_languages = on,
            Feature::InspectChangedCode => self.inspect_changed_code = on,
            Feature::InspectionAfterFixes => self.inspection_after_fixes = on,
        }
    }

    /// Load feature flags from (in priority order):
    ///
    /// 1. `.camerata/features.toml` relative to `cwd` (if present).
    /// 2. Defaults.
    ///
    /// After loading from config, env overrides are applied on top.
    ///
    /// This function is synchronous and infallible: a missing / malformed
    /// config file falls back to defaults rather than erroring, so the server
    /// always starts.
    pub fn load() -> Self {
        let mut flags = Self::load_from(std::path::Path::new(".camerata/features.toml"));
        flags.apply_env_overrides();
        flags
    }

    /// Load from the config file at `path`. Falls back to [`Default`] on any error (file not
    /// found, parse error, etc.).
    fn load_from(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .map(|text| Self::from_config_text(&text))
            .unwrap_or_default()
    }

    /// Parse config-file text. `model_prompt_redaction` is never read from it (environment only).
    fn from_config_text(text: &str) -> Self {
        toml::from_str::<Self>(text).unwrap_or_default()
    }

    /// Apply `CAMERATA_FEATURE_<UPPER_NAME>=false` env overrides on top of the
    /// current values. Only an explicit `"false"` (case-insensitive) disables a
    /// flag; absent or any other value leaves it as-is.
    fn apply_env_overrides(&mut self) {
        if env_is_false("CAMERATA_FEATURE_SOC2") {
            self.soc2 = false;
        }
        self.model_prompt_redaction = model_prompt_redaction_enabled();
        for feature in Feature::ALL {
            self.set(feature, feature.on_in_environment());
        }
        self.rule_languages_on = LanguageParking::switched_on_in_environment();
    }
}

/// Returns `true` iff the named env var exists AND its value is `"false"` (case-
/// insensitive). An absent, empty, or non-`"false"` value returns `false` (the
/// feature stays at its configured value).
fn env_is_false(var: &str) -> bool {
    std::env::var(var).is_ok_and(|v| is_false(&v))
}

fn is_false(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("false")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every part's variable unset, so a variable of the machine running the tests has no say.
    fn no_part_in_environment() -> Vec<camerata_test_env::EnvGuard> {
        Feature::ALL
            .iter()
            .map(|f| f.env_var().to_string())
            .chain(
                camerata_api_types::parked_languages::SWITCHABLE_LANGUAGES
                    .iter()
                    .map(|l| l.env_var()),
            )
            .map(|name| camerata_test_env::EnvGuard::remove(&name))
            .collect()
    }

    /// #1787: one language is switched on by its own variable, with the exact value `true`; the
    /// one switch for all of them switches every language on.
    #[test]
    #[serial_test::serial(process_env)]
    fn a_language_is_switched_on_by_its_own_variable() {
        let _clear = no_part_in_environment();
        let off = || {
            let mut flags = FeatureFlags::default();
            flags.apply_env_overrides();
            flags.language_parking().groups()
        };
        let all = ["csharp", "go", "java", "ruby", "rust"];
        assert_eq!(off(), all);
        let _go = camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_PARKED_LANGUAGES_GO", "true");
        let _java =
            camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_PARKED_LANGUAGES_JAVA", "yes");
        assert_eq!(off(), ["csharp", "java", "ruby", "rust"]);
        let _all = camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_PARKED_LANGUAGES", "true");
        assert!(off().is_empty());
    }

    #[test]
    fn every_part_but_the_comparison_of_app_and_server_is_off_by_default() {
        let flags = FeatureFlags::default();
        for feature in Feature::ALL {
            let on = feature == Feature::CompareAppAndServer;
            assert_eq!(flags.is_on(feature), on, "{feature:?}");
            assert_eq!(feature.is_on_by_default(), on, "{feature:?}");
            assert!(FeatureFlags::all_on().is_on(feature), "{feature:?}");
        }
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn each_part_is_switched_on_by_the_exact_word_true_and_by_nothing_else() {
        let _clear = no_part_in_environment();
        for feature in Feature::ALL {
            for (value, on) in [
                ("true", true),
                ("TRUE", false),
                ("True", false),
                (" true", false),
                ("1", false),
                ("yes", false),
                ("false", false),
                ("", false),
            ] {
                let _one = camerata_test_env::EnvGuard::set(feature.env_var(), value);
                let mut flags = FeatureFlags::default();
                flags.apply_env_overrides();
                assert_eq!(flags.is_on(feature), on, "{feature:?}={value:?}");
                for other in Feature::ALL.into_iter().filter(|o| *o != feature) {
                    let as_before = other.is_on_by_default();
                    assert_eq!(
                        flags.is_on(other),
                        as_before,
                        "{feature:?} switched {other:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_config_file_that_switches_every_part_on_changes_nothing() {
        let text: String = Feature::ALL
            .iter()
            .map(|f| format!("{} = true\n", f.name()))
            .collect();
        assert_eq!(
            FeatureFlags::from_config_text(&text),
            FeatureFlags::default()
        );
    }

    #[test]
    fn a_missing_broken_or_unreadable_file_leaves_every_part_off() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("features.toml");
        assert_eq!(FeatureFlags::load_from(&file), FeatureFlags::default());
        std::fs::write(&file, "routines = = true\n[[[").expect("write");
        assert_eq!(FeatureFlags::load_from(&file), FeatureFlags::default());
        std::fs::write(&file, [0xff, 0xfe, 0x00]).expect("write");
        assert_eq!(FeatureFlags::load_from(&file), FeatureFlags::default());
        // A folder where the file should be cannot be read at all.
        assert_eq!(FeatureFlags::load_from(dir.path()), FeatureFlags::default());
    }

    #[test]
    fn the_reported_names_are_the_parts_names() {
        let json = serde_json::to_value(FeatureFlags::all_on()).expect("json");
        for feature in Feature::ALL {
            assert_eq!(json[feature.name()], true, "{feature:?}");
        }
    }

    #[test]
    fn default_flags_are_all_true() {
        let flags = FeatureFlags::default();
        assert!(flags.soc2, "soc2 defaults to true");
        assert!(
            flags.model_prompt_redaction,
            "model_prompt_redaction defaults to ON: secrets are redacted before any model sees code"
        );
    }

    #[test]
    fn model_prompt_redaction_cannot_be_switched_off_by_a_config_file() {
        // A client repo can carry `.camerata/features.toml`; it must never be able to send that
        // client's own code to a model unredacted.
        let flags = FeatureFlags::from_config_text("model_prompt_redaction = false\nsoc2 = false");
        assert!(flags.model_prompt_redaction, "the file has no say");
        assert!(!flags.soc2, "other flags still come from the file");
    }

    #[test]
    fn a_features_toml_in_a_client_repo_has_no_effect_on_model_prompt_redaction() {
        let repo = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(repo.path().join(".camerata")).expect("mkdir");
        let file = repo.path().join(".camerata/features.toml");
        std::fs::write(&file, "model_prompt_redaction = false\n").expect("write");
        assert!(FeatureFlags::load_from(&file).model_prompt_redaction);
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn model_prompt_redaction_is_on_unless_the_environment_says_false() {
        let _unset = camerata_test_env::EnvGuard::remove(MODEL_PROMPT_REDACTION_ENV);
        assert!(model_prompt_redaction_enabled());
        assert_eq!(redaction_disabled_warning(), None);
        drop(_unset);
        let _off = camerata_test_env::EnvGuard::set(MODEL_PROMPT_REDACTION_ENV, "false");
        assert!(!model_prompt_redaction_enabled());
        let warning = redaction_disabled_warning().expect("a warning when it is off");
        assert!(warning.contains("redaction is OFF"), "{warning}");
        assert!(warning.contains(MODEL_PROMPT_REDACTION_ENV), "{warning}");
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn model_prompt_redaction_env_override_switches_it_off() {
        let _env =
            camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_MODEL_PROMPT_REDACTION", "false");
        let mut flags = FeatureFlags::default();
        flags.apply_env_overrides();
        assert!(!flags.model_prompt_redaction);
    }

    #[test]
    fn explicit_false_disables_flag() {
        let toml_src = r#"soc2 = false"#;
        let flags: FeatureFlags = toml::from_str(toml_src).expect("parses");
        assert!(!flags.soc2, "explicit soc2 = false disables the flag");
    }

    #[test]
    fn missing_field_defaults_to_true() {
        // An empty TOML file has no fields; every flag should be true.
        let flags: FeatureFlags = toml::from_str("").expect("empty toml parses");
        assert!(flags.soc2, "absent soc2 field defaults to true");
    }

    #[test]
    fn env_override_false_disables_flag() {
        // Simulate CAMERATA_FEATURE_SOC2=false by using the internal helper.
        // We can't set env vars in a safe test (parallel tests), so we test the
        // helper logic directly.
        assert!(env_is_false_str("false"));
        assert!(env_is_false_str("FALSE"));
        assert!(env_is_false_str("False"));
        assert!(!env_is_false_str("true"));
        assert!(!env_is_false_str(""));
        assert!(!env_is_false_str("0"));
    }

    /// `env_is_false` without the env-var lookup, so tests don't need to touch the real
    /// environment.
    fn env_is_false_str(val: &str) -> bool {
        is_false(val)
    }
}
