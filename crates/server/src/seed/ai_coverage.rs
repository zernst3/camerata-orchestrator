//! The `ai-coverage` variant (#725): the `clean` project, whose inspection records the AI layer of
//! its repo the way an inspection that builds the map of model call sites does. The stack comes
//! from the real stack detection and the map from the real extractor
//! ([`camerata_checks::model_calls::model_call_inventory`]), over the made-up files below, so the
//! click-through test reads an AI coverage statement whose every figure is in the saved record.

use camerata_checks::arch_checker::RepoView;
use camerata_checks::model_calls::{model_call_inventory, AiAppDomain};

use crate::onboard::propose::detect_stack;
use crate::onboard::ScanReport;

/// The made-up files whose AI layer the seed records: a dependency on an AI library and three
/// calls to a model, two naming their model and one taking it from a parameter.
pub(super) const AI_FILES: [(&str, &str); 2] = [
    ("package.json", r#"{"dependencies":{"openai":"^4.0.0"}}"#),
    (
        "src/assistant.ts",
        "import OpenAI from \"openai\";\n\
         const client = new OpenAI();\n\
         export function summarize(messages) {\n\
           return client.chat.completions.create({ model: \"acme-large-2\", messages });\n\
         }\n\
         export function classify(messages) {\n\
           return client.chat.completions.create({ model: \"acme-small-1\", messages });\n\
         }\n\
         export function answer(model, messages) {\n\
           return client.chat.completions.create({ model, messages });\n\
         }\n",
    ),
];

/// Record each repo's stack and map of model call sites on `report`, as the inspection would.
pub(super) fn record_ai_layer(report: &mut ScanReport) {
    let files: Vec<(String, String)> = AI_FILES
        .iter()
        .map(|(path, content)| (path.to_string(), content.to_string()))
        .collect();
    for repo in report.repos.clone() {
        let mut stack = detect_stack(&repo, &files);
        stack.ai_map = model_call_inventory(
            &RepoView {
                spec: &repo,
                files: &files,
            },
            AiAppDomain::Armed,
        );
        report.stacks.push(stack);
    }
}
