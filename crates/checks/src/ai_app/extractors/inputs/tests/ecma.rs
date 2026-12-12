//! Source kinds in JavaScript and TypeScript, each with a negative twin.

use super::*;

const HEAD: &str = "import express from \"express\";\nimport OpenAI from \"openai\";\nimport { db } from \"./db\";\nconst app = express();\nconst client = new OpenAI();\n";

fn route(body: &str) -> String {
    format!("{HEAD}app.post(\"/x\", async (req, res) => {{\n{body}\n  res.json(answer);\n}});\n")
}

fn call(content: &str) -> String {
    format!(
        "  const answer = await client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"user\", content: {content} }}],\n  }});"
    )
}

/// AC1: a request field and a database row in one prompt give two inputs with their source
/// kinds and names.
#[test]
fn a_request_field_and_a_database_row_give_two_inputs() {
    let source = route(&format!(
        "  const customer = await db.customer.findUnique({{ where: {{ id: req.body.customerId }} }});\n{}",
        call("`Ticket: ${req.body.ticketText}. Plan: ${customer.plan}`")
    ));
    let inputs = inputs_of(&[("src/reply.ts", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [
            input(InputSource::RequestField, "req.body.ticketText"),
            input(InputSource::DatabaseRead, "customer.plan"),
        ]
    );
}

/// The line of an input is where it joins the call.
#[test]
fn an_input_is_placed_at_the_line_it_joins_the_call() {
    let source = route(&call("req.body.ticketText"));
    let line = super::super::super::prompts::tests::line_of(&source, "content: req.body");
    let inputs = inputs_of(&[("src/reply.ts", &source)]);
    assert_eq!(inputs.items.len(), 1, "{inputs:#?}");
    assert_eq!(inputs.items[0].at.line, line);
    assert_eq!(inputs.items[0].at.file.as_str(), "src/reply.ts");
}

/// The user's own message is a user message, not just a request field.
#[test]
fn the_users_message_from_the_request_is_a_user_message() {
    let source = route(
        "  const { messages } = await req.json();\n  const answer = await client.chat.completions.create({ model: \"acme-chat-small-1\", messages });",
    );
    let inputs = inputs_of(&[("src/chat.ts", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [input(InputSource::UserMessage, "messages")]
    );
}

/// AC2: a field named `email` flowing in carries the hint; `title` does not.
#[test]
fn an_email_field_carries_the_hint_and_a_title_does_not() {
    let source = route(&format!(
        "  const customer = await db.customer.findFirst();\n{}",
        call("`Mail ${customer.email} about ${req.body.title}`")
    ));
    let inputs = inputs_of(&[("src/mail.ts", &source)]);
    assert_eq!(
        summary(&inputs),
        [
            input(InputSource::RequestField, "req.body.title"),
            personal(InputSource::DatabaseRead, "customer.email"),
        ]
    );
}

/// AC3: an input that arrives through a function the extractor cannot follow: the list says
/// "inputs not traced beyond this function" and lists nothing it did not see.
#[test]
fn an_input_through_an_unfollowed_function_is_not_traced_and_nothing_is_guessed() {
    let source = format!(
        "import {{ loadContext }} from \"./context\";\n{}",
        route(&format!(
            "  const context = await loadContext(req.body.accountId);\n{}",
            call("`Context: ${context}`")
        ))
    );
    let inputs = inputs_of(&[("src/ctx.ts", &source)]);
    assert_not_traced(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::Unknown, "context")]);
    assert!(
        !inputs.items.iter().any(|i| i.name.contains("accountId")),
        "an argument of an unfollowed call is not claimed to reach the model: {inputs:#?}"
    );
}

/// A parameter of a function that is not a route is not traced beyond the function.
#[test]
fn a_plain_parameter_is_not_traced() {
    let source = format!(
        "{HEAD}export async function reply(question) {{\n{}\n  return answer;\n}}\n",
        call("question")
    );
    let inputs = inputs_of(&[("src/q.ts", &source)]);
    assert_not_traced(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::Unknown, "question")]);
}

/// AC4: a prompt with constants only gives source kind `constant` and no hint.
#[test]
fn constants_only_give_constant_and_no_hint() {
    let source = format!(
        "{HEAD}const SYSTEM = \"You greet visitors.\";\nexport async function greet() {{\n  const answer = await client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: SYSTEM }}, {{ role: \"user\", content: \"Say hello to the email list.\" }}],\n  }});\n  return answer;\n}}\n"
    );
    let inputs = inputs_of(&[("src/greet.ts", &source)]);
    assert_complete(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::Constant, "SYSTEM")]);
}

/// Fixed text alone, with no named constant, is one constant input, so a call never reads as
/// sending nothing.
#[test]
fn fixed_text_alone_is_one_literal_constant() {
    let source = format!(
        "{HEAD}export async function greet() {{\n{}\n  return answer;\n}}\n",
        call("\"Say hello.\"")
    );
    let inputs = inputs_of(&[("src/greet.ts", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [input(InputSource::Constant, "<literal>")]
    );
}

/// The other source kinds: a file read, fetched web content, an uploaded file and the
/// environment.
#[test]
fn file_web_upload_and_environment_sources() {
    let source = format!(
        "import fs from \"node:fs\";\n{}",
        route(&format!(
            "  const faq = fs.readFileSync(\"data/faq.json\", \"utf8\");\n  const res = await fetch(req.body.url);\n  const page = await res.text();\n  const doc = req.file.buffer.toString();\n{}",
            call("`${faq} ${page} ${doc} ${process.env.ACME_TONE}`")
        ))
    );
    let inputs = inputs_of(&[("src/mix.ts", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [
            input(InputSource::FileRead, "faq"),
            input(InputSource::FetchedWebContent, "page"),
            input(InputSource::UploadedFile, "doc"),
            input(InputSource::Environment, "process.env.ACME_TONE"),
        ]
    );
}

/// One level of a direct helper call in the same file is followed; a second level is not.
#[test]
fn one_level_of_a_same_file_helper_is_followed_and_a_second_is_not() {
    let source = format!(
        "{HEAD}function customerLine(customer) {{\n  return `Write to ${{customer.email}}`;\n}}\nfunction deeper(customer) {{\n  return customerLine(customer);\n}}\n{}",
        route(&format!(
            "  const customer = await db.customer.findFirst();\n{}",
            call("customerLine(customer)")
        ))
        .replacen(HEAD, "", 1)
    );
    let inputs = inputs_of(&[("src/helper.ts", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [personal(InputSource::DatabaseRead, "customer.email")]
    );

    let two = source.replace(
        "content: customerLine(customer)",
        "content: deeper(customer)",
    );
    assert_ne!(two, source);
    let inputs = inputs_of(&[("src/helper.ts", &two)]);
    assert_not_traced(&inputs);
}

/// An array's `find` is not a database read: the value it returns is not traced.
#[test]
fn an_array_find_is_not_a_database_read() {
    let source = route(&format!(
        "  const item = req.body.items.find((i) => i.primary);\n{}",
        call("`Item: ${item.label}`")
    ));
    let inputs = inputs_of(&[("src/find.ts", &source)]);
    assert!(
        !inputs
            .items
            .iter()
            .any(|i| i.source == InputSource::DatabaseRead),
        "{inputs:#?}"
    );
}
