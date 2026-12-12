//! The EM's round 1 must-fixes (PR 1093): each shape fails closed, never complete and `false`.

use super::*;

const OPENAI: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\n";
const PY_FLASK: &str = "from flask import Flask, request\nfrom openai import OpenAI\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n";

/// Must-fix 1 and 2: a message list changed after it is written (`push`) keeps the data added
/// later, and a list the call reads through a name with more than one value is not called
/// complete.
#[test]
fn a_message_pushed_after_the_list_is_written_reaches_the_prompt() {
    let source = format!(
        "{OPENAI}export async function reply(req, res) {{\n  const messages = [{{ role: \"system\", content: \"You help.\" }}];\n  messages.push({{ role: \"user\", content: req.body.question }});\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let site = one_site(&[("src/reply.ts", &source)]);
    assert!(
        site.prompts
            .items
            .iter()
            .any(|p| includes_input(p) == Some(true)),
        "{:#?}",
        site.prompts
    );
    assert!(
        reason_of_list(&site.prompts).contains("not split by role"),
        "{:#?}",
        site.prompts
    );
}

/// The same in Python with `append`.
#[test]
fn a_python_message_appended_after_the_list_is_written_reaches_the_prompt() {
    let source = format!(
        "{PY_FLASK}@app.post(\"/reply\")\ndef reply():\n    question = request.json[\"question\"]\n    messages = [{{\"role\": \"system\", \"content\": \"You help.\"}}]\n    messages.append({{\"role\": \"user\", \"content\": question}})\n    return client.chat.completions.create(model=\"acme-chat-small-1\", messages=messages)\n"
    );
    let site = one_site(&[("app/reply.py", &source)]);
    assert!(
        site.prompts
            .items
            .iter()
            .any(|p| includes_input(p) == Some(true)),
        "{:#?}",
        site.prompts
    );
    assert!(!site.prompts.is_complete(), "{:#?}", site.prompts);
}

/// A message's content set through a subscript after the list is written.
#[test]
fn a_python_content_set_through_a_subscript_reaches_the_prompt() {
    let source = format!(
        "{PY_FLASK}@app.post(\"/reply\")\ndef reply():\n    question = request.json[\"question\"]\n    messages = [{{\"role\": \"system\", \"content\": \"You help.\"}}, {{\"role\": \"user\", \"content\": \"\"}}]\n    messages[1][\"content\"] = f\"Answer: {{question}}\"\n    return client.chat.completions.create(model=\"acme-chat-small-1\", messages=messages)\n"
    );
    let site = one_site(&[("app/reply.py", &source)]);
    assert!(
        site.prompts
            .items
            .iter()
            .any(|p| includes_input(p) == Some(true)),
        "{:#?}",
        site.prompts
    );
    assert!(!site.prompts.is_complete(), "{:#?}", site.prompts);
}

/// An assignment made inside a callback reaches the function that reads the name: the text it
/// adds comes from the callback's own parameter, which is not traced.
#[test]
fn text_added_inside_a_for_each_callback_is_not_traced() {
    let source = format!(
        "{OPENAI}export async function answer(docs) {{\n  let context = \"\";\n  docs.forEach((d) => {{\n    context += d.text;\n  }});\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: `Use: ${{context}}` }}, {{ role: \"user\", content: \"Hi.\" }}],\n  }});\n}}\n"
    );
    let prompts = one_site(&[("src/answer.ts", &source)]).prompts.items;
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(includes_input(&instruction), None, "{instruction:#?}");
    assert_eq!(instruction.note, not_traced());
}

/// A value built inside a callback passed to `.map(...)` is not traced.
#[test]
fn text_built_inside_a_map_callback_is_not_traced() {
    let source = format!(
        "{OPENAI}export async function answer(req) {{\n  const docs = [\"Acme returns.\", \"Acme shipping.\"];\n  const context = docs.map((d) => d + req.body.q).join(\"\\n\");\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: context }}, {{ role: \"user\", content: \"Hi.\" }}],\n  }});\n}}\n"
    );
    let prompts = one_site(&[("src/answer.ts", &source)]).prompts.items;
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_ne!(
        includes_input(&instruction),
        Some(false),
        "{instruction:#?}"
    );
    assert_eq!(instruction.note, not_traced());
}

/// Must-fix 2: a message list held in a variable is split by role, at the literal's lines (fixed
/// text at its literal, so the instruction is at the constant).
#[test]
fn a_message_list_in_a_variable_is_split_by_role() {
    let source = format!(
        "{OPENAI}const SYSTEM = \"You sort Acme tickets.\"; // system-line\nexport async function tag(req) {{\n  const messages = [\n    {{ role: \"system\", content: SYSTEM }},\n    {{ role: \"user\", content: req.body.question }}, // user-line\n  ];\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/tag.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let message = in_role(&prompts, PromptRole::Messages);
    assert_eq!(instruction.span.start_line, line_of(&source, "system-line"));
    assert_eq!(message.span.start_line, line_of(&source, "user-line"));
    assert_eq!(includes_input(&instruction), Some(false));
    assert_eq!(includes_input(&message), Some(true));
}

/// The same in Python.
#[test]
fn a_python_message_list_in_a_variable_is_split_by_role() {
    let source = format!(
        "{PY_FLASK}@app.post(\"/tag\")\ndef tag():\n    messages = [\n        {{\"role\": \"system\", \"content\": \"You sort Acme tickets.\"}},  # system-line\n        {{\"role\": \"user\", \"content\": request.json[\"question\"]}},  # user-line\n    ]\n    return client.chat.completions.create(model=\"acme-chat-small-1\", messages=messages)\n"
    );
    let prompts = complete_prompts(&[("app/tag.py", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let message = in_role(&prompts, PromptRole::Messages);
    assert_eq!(instruction.span.start_line, line_of(&source, "system-line"));
    assert_eq!(message.span.start_line, line_of(&source, "user-line"));
    assert_eq!(includes_input(&message), Some(true));
}

/// A message list assigned twice is not split, and the list says why.
#[test]
fn a_message_list_assigned_twice_is_not_split_and_says_why() {
    let source = format!(
        "{OPENAI}export async function tag(req) {{\n  let messages = [{{ role: \"system\", content: \"You sort tickets.\" }}];\n  if (req.body.short) {{\n    messages = [{{ role: \"system\", content: \"Be brief.\" }}];\n  }}\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let site = one_site(&[("src/tag.ts", &source)]);
    assert!(
        reason_of_list(&site.prompts).contains("not split by role"),
        "{:#?}",
        site.prompts
    );
}

/// Must-fix 3: a positional model id is not a prompt.
#[test]
fn a_positional_model_id_is_not_a_prompt() {
    for (path, source) in [
        (
            "app/gm.py",
            "import google.generativeai as genai\n\n\ndef make():\n    return genai.GenerativeModel(\"acme-model-1\")\n",
        ),
        (
            "app/lc.py",
            "from langchain.chat_models import init_chat_model\n\n\ndef make():\n    return init_chat_model(\"acme-model-1\")\n",
        ),
    ] {
        let site = one_site(&[(path, source)]);
        assert!(site.prompts.items.is_empty(), "{path}: {:#?}", site.prompts);
        assert!(
            reason_of_list(&site.prompts).starts_with("no prompt is passed at this call"),
            "{path}: {:#?}",
            site.prompts
        );
        assert!(!site.inputs.is_complete(), "{path}: {:#?}", site.inputs);
    }
}

/// A positional model id beside a system instruction: only the instruction is a prompt.
#[test]
fn a_positional_model_id_beside_an_instruction_gives_only_the_instruction() {
    let source = "import google.generativeai as genai\n\nSYS = \"You help Acme shoppers.\"\n\n\ndef make():\n    return genai.GenerativeModel(\"acme-model-1\", system_instruction=SYS)\n";
    let prompts = complete_prompts(&[("app/gm.py", source)]);
    assert_eq!(prompts.len(), 1, "{prompts:#?}");
    assert_eq!(prompts[0].role, PromptRole::Instruction);
}

/// Request options after the options object are not a prompt.
#[test]
fn request_options_after_the_options_object_are_not_a_prompt() {
    let source = format!(
        "{OPENAI}export async function f(requestOptions) {{\n  return client.chat.completions.create(\n    {{ model: \"acme-chat-small-1\", messages: [{{ role: \"user\", content: \"Hi.\" }}] }},\n    requestOptions,\n  );\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    assert_eq!(prompts.len(), 1, "{prompts:#?}");
}

/// Must-fix 4: a local string first argument is not "options from outside this function".
#[test]
fn a_local_string_first_argument_gets_a_true_reason() {
    let source = format!(
        "{OPENAI}export async function f(req) {{\n  const prompt = `Answer: ${{req.body.q}}`;\n  return client.chat.completions.create(prompt);\n}}\n"
    );
    let site = one_site(&[("src/f.ts", &source)]);
    let reason = reason_of_list(&site.prompts);
    assert!(!reason.contains("outside this function"), "{reason}");
    assert!(reason.contains("not an options object"), "{reason}");
}

/// A parameter first argument keeps the outside reason.
#[test]
fn a_parameter_first_argument_keeps_the_outside_reason() {
    let source = format!(
        "{OPENAI}export async function f(params) {{\n  return client.chat.completions.create(params);\n}}\n"
    );
    let site = one_site(&[("src/f.ts", &source)]);
    assert!(
        reason_of_list(&site.prompts).contains("outside this function"),
        "{:#?}",
        site.prompts
    );
}

/// A call shape that takes its prompt positionally reads a local first argument as the
/// message. No listed JavaScript call site takes a positional prompt today (the older Google
/// SDK's `generateContent` is on a model object, not a call site), so this pins the read on the
/// Google Gen AI SDK's `models.generateContent` given a string.
#[test]
fn a_positional_prompt_held_in_a_local_is_the_message() {
    let source = "import { GoogleGenAI } from \"@google/genai\";\nconst ai = new GoogleGenAI({});\nexport async function f(req) {\n  const prompt = `Answer: ${req.body.q}`;\n  return ai.models.generateContent(prompt);\n}\n";
    let prompts = complete_prompts(&[("src/f.ts", source)]);
    let message = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&message), PromptKind::InlineLiteral);
    assert_eq!(includes_input(&message), Some(true));
}

/// A message list given as a parameter and added to here is not text written in the code: its
/// kind is not determined, never an inline literal of known size.
#[test]
fn a_parameter_list_added_to_is_not_an_inline_literal() {
    let source = format!(
        "{OPENAI}export async function reply(messages) {{\n  messages.push({{ role: \"user\", content: \"Hi.\" }});\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let site = one_site(&[("src/reply.ts", &source)]);
    let [prompt] = site.prompts.items.as_slice() else {
        panic!("{:#?}", site.prompts);
    };
    assert!(prompt.kind.value().is_none(), "{prompt:#?}");
    assert!(prompt.size.value().is_none(), "{prompt:#?}");
    assert_eq!(includes_input(prompt), None, "{prompt:#?}");
    assert!(reason_of_list(&site.prompts).contains("not split by role"));
}

/// A role word (`"user"`) is not prompt text: a list built only from values is built from
/// variables, not an inline literal.
#[test]
fn a_role_word_is_not_prompt_text() {
    let source = format!(
        "{OPENAI}export async function reply(req) {{\n  const messages = [];\n  messages.push({{ role: \"user\", content: req.body.question }});\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let site = one_site(&[("src/reply.ts", &source)]);
    let [prompt] = site.prompts.items.as_slice() else {
        panic!("{:#?}", site.prompts);
    };
    assert_eq!(kind(prompt), PromptKind::BuiltFromVariables, "{prompt:#?}");
    assert_eq!(includes_input(prompt), Some(true));
}

/// A parameter reassigned from itself (`question = question.strip()`) keeps the parameter's
/// value: never read as sending no data.
#[test]
fn a_parameter_reassigned_from_itself_is_not_traced() {
    let source = "from openai import OpenAI\n\nclient = OpenAI()\n\n\ndef answer(question):\n    question = question.strip()\n    return client.chat.completions.create(model=\"acme-chat-small-1\", messages=[{\"role\": \"user\", \"content\": question}])\n";
    let prompts = complete_prompts(&[("app/answer.py", source)]);
    let message = in_role(&prompts, PromptRole::Messages);
    assert_eq!(includes_input(&message), None, "{message:#?}");
    assert_eq!(message.note, not_traced());
}

/// A JavaScript write through a field after the list is written (`messages[0].content = q`).
#[test]
fn a_content_set_through_a_field_reaches_the_prompt() {
    let source = format!(
        "{OPENAI}export async function reply(req) {{\n  const messages = [{{ role: \"user\", content: \"\" }}];\n  messages[0].content = req.body.question;\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let site = one_site(&[("src/reply.ts", &source)]);
    assert!(
        site.prompts
            .items
            .iter()
            .any(|p| includes_input(p) == Some(true)),
        "{:#?}",
        site.prompts
    );
    assert!(!site.prompts.is_complete(), "{:#?}", site.prompts);
}

/// A Python `nonlocal` name assigned in a nested function belongs to the function that declares
/// it: what the nested function adds is not traced.
#[test]
fn a_nonlocal_assignment_belongs_to_the_declaring_function() {
    let source = "from openai import OpenAI\n\nclient = OpenAI()\n\n\ndef answer(docs):\n    context = \"\"\n\n    def add(d):\n        nonlocal context\n        context = context + d\n\n    for d in docs:\n        add(d)\n    return client.chat.completions.create(model=\"acme-chat-small-1\", messages=[{\"role\": \"system\", \"content\": f\"Use: {context}\"}, {\"role\": \"user\", \"content\": \"Hi.\"}])\n";
    let prompts = complete_prompts(&[("app/answer.py", source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(includes_input(&instruction), None, "{instruction:#?}");
    assert_eq!(instruction.note, not_traced());
}

/// A JavaScript `var` that redeclares a parameter from itself (`var q = q.trim()`) keeps the
/// parameter's value.
#[test]
fn a_var_redeclaring_a_parameter_from_itself_is_not_traced() {
    let source = format!(
        "{OPENAI}export async function answer(q) {{\n  var q = q.trim();\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages: [{{ role: \"user\", content: q }}] }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/answer.ts", &source)]);
    let message = in_role(&prompts, PromptRole::Messages);
    assert_eq!(includes_input(&message), None, "{message:#?}");
    assert_eq!(message.note, not_traced());
}

/// A function's own declaration of a name stays in that function: it never adds to the module's
/// value of the same name.
#[test]
fn a_shadowing_declaration_stays_in_its_function() {
    let source = format!(
        "{OPENAI}const prompt = \"You help Acme shoppers.\";\nfunction echo(req) {{\n  const prompt = req.body.q;\n  return prompt;\n}}\nexport async function answer() {{\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages: [{{ role: \"system\", content: prompt }}, {{ role: \"user\", content: \"Hi.\" }}] }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/answer.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::InlineLiteral);
    assert_eq!(
        includes_input(&instruction),
        Some(false),
        "{instruction:#?}"
    );
}

/// Options written as an object and then changed say so.
#[test]
fn options_changed_after_they_are_written_say_so() {
    let source = format!(
        "{OPENAI}export async function f(req) {{\n  const params = {{ model: \"acme-chat-small-1\", messages: [{{ role: \"system\", content: \"You help.\" }}] }};\n  params.messages.push({{ role: \"user\", content: req.body.q }});\n  return client.chat.completions.create(params);\n}}\n"
    );
    let site = one_site(&[("src/f.ts", &source)]);
    assert!(
        reason_of_list(&site.prompts).contains("changed after they are written"),
        "{:#?}",
        site.prompts
    );
}

/// The reason of a list that is not complete.
#[track_caller]
pub(crate) fn reason_of_list<T: std::fmt::Debug>(
    list: &crate::ai_app::inventory::Traced<T>,
) -> String {
    match &list.completeness {
        Completeness::NotDetermined { reason } => reason.as_str().to_string(),
        other => panic!("expected not determined, got {other:?}: {list:#?}"),
    }
}
