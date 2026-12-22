//! The `ai-coverage` variant (#725): the `clean` project, whose inspection records the AI layer of
//! its repo the way an inspection that builds the map of model call sites does. The stack comes
//! from the real stack detection and the map from the inspection's own entry point
//! ([`crate::onboard::ai_call_map::for_repo`]), over the made-up files below, so the
//! click-through test reads an AI coverage statement whose every figure is in the saved record.

use camerata_checks::extract::highlight_budget::HighlightBudget;

use crate::ai_inventory::MapRead;
use crate::onboard::ai_call_map::for_repo;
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
        let stack = detect_stack(&repo, &files);
        let read = MapRead {
            walk_skipped: 0,
            code_left_out: 0,
            stopped_at_limit: false,
            repo: &repo,
            highlight_budget: HighlightBudget::unhurried(),
        };
        report.ai_call_map.record(for_repo(&stack, &files, read));
        report.stacks.push(stack);
    }
}
