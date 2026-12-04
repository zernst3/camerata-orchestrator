//! A check and an extractor written the way a slot file is, used by the registry tests to show
//! that a story registers its work from its own file. Made-up rule id and library name.

use crate::ai_app::inventory::{
    AiInventory, CallSite, Fact, Found, Language, Location, ModelId, RepoPath, Scope,
};
use crate::ai_app::registry::{AiCheckReport, AiExtractor, AiMapCheck, CoverageNote};
use crate::arch_checker::{ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};

pub const DEMO_RULE: &str = "DEMO-AI-LATEST-ALIAS-1";

/// The demo check: a model id ending in `-latest` is a finding; a model id the map does not
/// settle is a coverage note, never a finding.
pub struct DemoCheck;

impl AiMapCheck for DemoCheck {
    fn rule_ids(&self) -> &'static [&'static str] {
        &[DEMO_RULE]
    }

    fn check(&self, map: &AiInventory, _repo: &RepoView<'_>) -> AiCheckReport {
        let mut report = AiCheckReport::default();
        for site in map.call_sites() {
            match &site.model {
                ModelId::NotDetermined { reason } => report.coverage_notes.push(CoverageNote {
                    rule_id: DEMO_RULE.to_string(),
                    entry: Some(site.id().clone()),
                    reason: reason.clone(),
                }),
                model => {
                    if model.value().is_some_and(|v| v.ends_with("-latest")) {
                        report.violations.push(ArchViolation {
                            grade: ViolationGrade::Defect,
                            rule_id: DEMO_RULE.to_string(),
                            file: site.location().file.to_string(),
                            line: site.location().line as usize,
                            object: Some(site.id().to_string()),
                            message: "unpinned".to_string(),
                            severity: SEVERITY_MEDIUM,
                        });
                    }
                }
            }
        }
        report
    }
}

/// The slot function, exactly as a slot file has it.
pub fn register_check() -> Option<Box<dyn AiMapCheck>> {
    Some(Box::new(DemoCheck))
}

/// The demo extractor: every line holding `acme.generate(` is a call site at the module top
/// level; enriching reads a `model: "..."` literal on the same line.
pub struct DemoExtractor;

const CALL: &str = "acme.generate(";

impl AiExtractor for DemoExtractor {
    fn locate(&self, repo: &RepoView<'_>, found: &mut Found) {
        for (path, content) in repo.files {
            let Ok(file) = RepoPath::new(path) else {
                continue;
            };
            for (i, line) in content.lines().enumerate() {
                if let Some(col) = line.find(CALL) {
                    found.call_sites.push(CallSite::new(
                        Location {
                            file: file.clone(),
                            line: i as u32 + 1,
                            column: col as u32 + 1,
                            scope: Scope::Module,
                        },
                        Language::JavaScript,
                        "acme-ai",
                    ));
                }
            }
        }
    }

    fn enrich(&self, repo: &RepoView<'_>, map: &mut AiInventory) {
        for site in map.call_sites_mut() {
            let file = site.location().file.as_str();
            let line = site.location().line as usize;
            let text = repo
                .files
                .iter()
                .find(|(p, _)| p == file)
                .and_then(|(_, c)| c.lines().nth(line - 1))
                .unwrap_or_default();
            site.provider = Fact::determined("acme".to_string());
            if let Some(rest) = text.split("model: \"").nth(1) {
                if let Some(value) = rest.split('"').next() {
                    site.model = ModelId::Literal {
                        value: value.to_string(),
                    };
                }
            }
        }
    }
}

/// The slot function, exactly as a slot file has it.
pub fn register_extractor() -> Option<Box<dyn AiExtractor>> {
    Some(Box::new(DemoExtractor))
}
