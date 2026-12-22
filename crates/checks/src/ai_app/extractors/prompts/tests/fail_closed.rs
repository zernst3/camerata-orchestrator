//! Recall first: a prompt the extractor cannot place is listed as not determined with a plain
//! reason, and a prompt list the extractor could not read whole is never called complete.

use super::*;

const OPENAI: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\n";

/// Options passed in from outside the function: nothing is listed as if it were all, and the
/// list says why.
#[test]
fn options_from_a_parameter_leave_the_list_not_determined() {
    let source = format!(
        "{OPENAI}export async function run(params) {{\n  return client.chat.completions.create({{ ...params, model: \"acme-chat-small-1\" }});\n}}\n"
    );
    let site = one_site(&[("src/run.ts", &source)]);
    match &site.prompts.completeness {
        Completeness::NotDetermined { reason } => {
            assert!(reason.as_str().contains("spread"), "{reason}")
        }
        other => panic!("expected not determined, got {other:?}"),
    }
}

/// A Python call that passes `**kwargs` is not determined the same way.
#[test]
fn python_keyword_unpacking_leaves_the_list_not_determined() {
    let source = "from openai import OpenAI\n\nclient = OpenAI()\n\n\ndef run(**options):\n    return client.chat.completions.create(model=\"acme-chat-small-1\", **options)\n";
    let site = one_site(&[("app/run.py", source)]);
    assert!(!site.prompts.is_complete(), "{:?}", site.prompts);
}

/// A call that makes a model object passes no prompt at the call: the prompt goes to the object
/// later, which is not followed, so the list is not determined rather than empty and complete.
#[test]
fn a_model_object_construction_has_no_prompt_and_says_why() {
    let source = "import { ChatOpenAI } from \"@langchain/openai\";\nexport const chat = new ChatOpenAI({ model: \"acme-chat-small-1\" });\n";
    let site = one_site(&[("src/chat.ts", source)]);
    assert!(site.prompts.items.is_empty());
    match &site.prompts.completeness {
        Completeness::NotDetermined { reason } => {
            assert!(reason.as_str().contains("no prompt"), "{reason}")
        }
        other => panic!("expected not determined, got {other:?}"),
    }
}

/// A file read whose path the code builds at runtime is listed, with its kind not determined.
#[test]
fn a_file_read_with_a_computed_path_is_listed_not_determined() {
    let source = format!(
        "import fs from \"node:fs\";\n{OPENAI}export async function f(name) {{\n  const text = fs.readFileSync(`prompts/${{name}}.txt`, \"utf8\");\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: text }}],\n  }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let reason = reason_of(&instruction.kind);
    assert!(reason.contains("builds at runtime"), "{reason}");
}

/// A prompt that is a local variable assigned twice gives one prompt that says both kinds are
/// possible only through its reason: never a guess at one of them.
#[test]
fn a_prompt_variable_with_two_kinds_is_not_determined() {
    let source = format!(
        "import fs from \"node:fs\";\n{OPENAI}export async function f(useFile) {{\n  let text = \"Fixed text.\";\n  if (useFile) {{\n    text = fs.readFileSync(\"prompts/a.txt\", \"utf8\");\n  }}\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: text }}],\n  }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let reason = reason_of(&instruction.kind);
    assert!(reason.contains("more than one"), "{reason}");
}

/// A call in a file the reader was not given (a map built from other files) is not determined.
#[test]
fn a_site_whose_file_is_missing_is_not_determined() {
    let source = format!(
        "{OPENAI}export async function f() {{\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages: [] }});\n}}\n"
    );
    let owned = vec![("src/f.ts".to_string(), source)];
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &owned,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let mut map = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    let empty: Vec<(String, String)> = Vec::new();
    let other = RepoView {
        spec: "acme/acme-shop",
        files: &empty,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let readings = crate::ai_app::extractors::prompts::read_calls(&other, &map);
    crate::ai_app::extractors::prompts::fill(&mut map, &readings);
    crate::ai_app::extractors::inputs::fill(&mut map, &readings);
    let site = &map.call_sites()[0];
    assert!(!site.prompts.is_complete(), "{:?}", site.prompts);
    assert!(!site.inputs.is_complete(), "{:?}", site.inputs);
}

/// An empty message list at the call is a complete, empty list: the code shows no prompt.
#[test]
fn an_empty_literal_message_list_is_complete_and_empty() {
    let source = format!(
        "{OPENAI}export async function f() {{\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages: [] }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    assert!(prompts.is_empty(), "{prompts:#?}");
}

/// A path put together from names that each hold the one before a hundred times has more parts
/// than the trace follows: its kind is not determined, and the trace finishes.
#[test]
fn a_file_path_with_too_many_parts_is_not_determined() {
    let mut names = String::from("  const p0 = \"a\";\n");
    for i in 1..4 {
        let parts = vec![format!("p{}", i - 1); 100].join(", ");
        names.push_str(&format!("  const p{i} = path.join({parts});\n"));
    }
    let source = format!(
        "import fs from \"node:fs\";\nimport path from \"node:path\";\n{OPENAI}export async function f() {{\n{names}  const text = fs.readFileSync(p3, \"utf8\");\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: text }}],\n  }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let reason = reason_of(&instruction.kind);
    assert!(reason.contains("builds at runtime"), "{reason}");
}
