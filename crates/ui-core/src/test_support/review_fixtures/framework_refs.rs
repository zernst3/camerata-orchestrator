//! The framework references of the `detail/framework-references` gallery state (#762): a row whose
//! rule relates to two published framework items, one with a long title, as the server sends
//! them (`SiteRow::framework_references`). Test data only: no rule of the corpus carries these.

use camerata_api_types::review_view::{FrameworkReferenceView, FrameworkReferencesView, SiteRow};

/// The fixed disclaimer, word for word as the server sends it. The gallery's own test holds it to
/// the server's single source (`camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER`).
pub const DISCLAIMER: &str = "These references name the published framework items each finding \
     relates to. They are material for your own review and say nothing about whether your \
     product or organization follows any framework.";

/// The labels the state shows, in the order every surface lists them.
pub const LABELS: [&str; 2] = [
    "EU AI Act, Article 50 (relates to)",
    "Artificial Intelligence Risk Management Framework (AI RMF 1.0), MEASURE 2.7 (relates to)",
];

/// The references, with the disclaimer.
pub fn references() -> FrameworkReferencesView {
    FrameworkReferencesView {
        references: vec![
            FrameworkReferenceView {
                framework: "eu-ai-act".to_string(),
                framework_name: "EU AI Act".to_string(),
                reference: "Article 50".to_string(),
                title: "Transparency obligations for providers and deployers of certain AI \
                        systems"
                    .to_string(),
                url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
                relation: "relates to".to_string(),
                label: LABELS[0].to_string(),
            },
            FrameworkReferenceView {
                framework: "nist-ai-rmf".to_string(),
                framework_name: "Artificial Intelligence Risk Management Framework (AI RMF 1.0)"
                    .to_string(),
                reference: "MEASURE 2.7".to_string(),
                title: "AI system security and resilience, as identified in the MAP function, \
                        are evaluated and documented"
                    .to_string(),
                url: "https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-1.pdf".to_string(),
                relation: "relates to".to_string(),
                label: LABELS[1].to_string(),
            },
        ],
        note: DISCLAIMER.to_string(),
    }
}

/// `row` with the references.
pub fn mapped(mut row: SiteRow) -> SiteRow {
    row.framework_references = Some(references());
    row
}
