//! The size classes: one table of thresholds, pinned at each boundary.

use super::*;
use crate::ai_app::extractors::prompts::keys::{size_class, SIZE_CLASSES};

#[test]
fn the_size_table_is_pinned() {
    assert_eq!(
        SIZE_CLASSES,
        &[
            (PromptSize::Short, 400),
            (PromptSize::Medium, 4_000),
            (PromptSize::Long, usize::MAX),
        ]
    );
    assert_eq!(size_class(0), PromptSize::Short);
    assert_eq!(size_class(399), PromptSize::Short);
    assert_eq!(size_class(400), PromptSize::Medium);
    assert_eq!(size_class(3_999), PromptSize::Medium);
    assert_eq!(size_class(4_000), PromptSize::Long);
}

/// The size counts characters, not bytes, of the fixed text only.
#[test]
fn a_long_inline_prompt_is_long_and_a_template_counts_its_fixed_text() {
    let long = "a".repeat(4_000);
    let source = format!(
        "import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function f(x) {{\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: \"{long}\" }}, {{ role: \"user\", content: `{}${{x}}` }}],\n  }});\n}}\n",
        "é".repeat(399)
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    assert_eq!(
        size(&in_role(&prompts, PromptRole::Instruction)),
        Some(PromptSize::Long)
    );
    assert_eq!(
        size(&in_role(&prompts, PromptRole::Messages)),
        Some(PromptSize::Short),
        "399 two-byte characters are 399 characters"
    );
}

/// A template file's size is its file's character count; a template file the inspection was
/// not given has no size, with the reason.
#[test]
fn a_template_files_size_is_its_files_and_a_missing_file_has_none() {
    let source = "import fs from \"node:fs\";\nimport OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function f() {\n  return client.chat.completions.create({\n    model: \"acme-chat-small-1\",\n    messages: [{ role: \"system\", content: fs.readFileSync(\"prompts/a.prompt\", \"utf8\") }],\n  });\n}\n";
    let long = "b".repeat(500);
    let prompts = complete_prompts(&[("src/f.ts", source), ("prompts/a.prompt", &long)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), template("prompts/a.prompt"));
    assert_eq!(size(&instruction), Some(PromptSize::Medium));
    let prompts = complete_prompts(&[("src/f.ts", source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), template("prompts/a.prompt"));
    assert!(reason_of(&instruction.size).contains("not among the files"));
}
