//! Source kinds in Python, each with a negative twin.

use super::*;

const HEAD: &str = "from fastapi import Depends, FastAPI, UploadFile\nfrom openai import OpenAI\n\napp = FastAPI()\nclient = OpenAI()\n\n";

fn call(content: &str) -> String {
    format!(
        "    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{{\"role\": \"user\", \"content\": {content}}}],\n    )\n"
    )
}

/// AC1 in Python: a request body field and a database row.
#[test]
fn a_request_field_and_a_database_row_give_two_inputs() {
    let source = format!(
        "{HEAD}@app.post(\"/reply\")\ndef reply(body: ReplyRequest, session=Depends(get_session)):\n    customer = session.query(Customer).filter(Customer.id == body.customer_id).first()\n{}",
        call("f\"Ticket: {body.ticket_text}. Plan: {customer.plan}\"")
    );
    let inputs = inputs_of(&[("app/reply.py", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [
            input(InputSource::RequestField, "body.ticket_text"),
            input(InputSource::DatabaseRead, "customer.plan"),
        ]
    );
}

/// AC2 in Python: `customer_email` carries the hint, `title` does not.
#[test]
fn a_customer_email_field_carries_the_hint() {
    let source = format!(
        "{HEAD}@app.post(\"/mail\")\ndef mail(body: MailRequest):\n{}",
        call("f\"{body.customer_email} {body.title}\"")
    );
    let inputs = inputs_of(&[("app/mail.py", &source)]);
    assert_eq!(
        summary(&inputs),
        [
            personal(InputSource::RequestField, "body.customer_email"),
            input(InputSource::RequestField, "body.title"),
        ]
    );
}

/// Flask's request object: a user message, and an uploaded file.
#[test]
fn flask_request_message_and_uploaded_file() {
    let source = "from flask import Flask, request\nfrom openai import OpenAI\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n@app.post(\"/ask\")\ndef ask():\n    question = request.json[\"message\"]\n    attachment = request.files[\"doc\"].read()\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": f\"{question} {attachment}\"}],\n    )\n";
    let inputs = inputs_of(&[("app/ask.py", source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [
            input(InputSource::UserMessage, "question"),
            input(InputSource::UploadedFile, "attachment"),
        ]
    );
}

/// A FastAPI `UploadFile` parameter is an uploaded file.
#[test]
fn an_upload_file_parameter_is_an_uploaded_file() {
    let source = format!(
        "{HEAD}@app.post(\"/summarize\")\nasync def summarize(file: UploadFile):\n    text = (await file.read()).decode()\n{}",
        call("text")
    );
    let inputs = inputs_of(&[("app/sum.py", &source)]);
    assert_eq!(summary(&inputs), [input(InputSource::UploadedFile, "text")]);
}

/// AC3 in Python: an imported helper is not followed.
#[test]
fn an_imported_helper_is_not_traced() {
    let source = format!(
        "from .context import load_context\n{HEAD}@app.post(\"/ctx\")\ndef ctx(body: CtxRequest):\n    context = load_context(body.account_id)\n{}",
        call("context")
    );
    let inputs = inputs_of(&[("app/ctx.py", &source)]);
    assert_not_traced(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::Unknown, "context")]);
}

/// AC4 in Python: constants only.
#[test]
fn constants_only_give_constant() {
    let source = format!(
        "{HEAD}GREETING = \"Say hello.\"\n\n\ndef greet():\n{}",
        call("GREETING")
    );
    let inputs = inputs_of(&[("app/greet.py", &source)]);
    assert_complete(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::Constant, "GREETING")]);
}

/// File reads, web fetches and the environment in Python.
#[test]
fn file_web_and_environment_sources() {
    let source = format!(
        "import os\nimport requests\n{HEAD}def brief(url):\n    notes = open(\"data/notes.csv\").read()\n    page = requests.get(\"https://example.com/status\").text\n    tone = os.getenv(\"ACME_TONE\")\n{}",
        call("f\"{notes} {page} {tone}\"")
    );
    let inputs = inputs_of(&[("app/brief.py", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [
            input(InputSource::FileRead, "notes"),
            input(InputSource::FetchedWebContent, "page"),
            input(InputSource::Environment, "tone"),
        ]
    );
}

/// One level of a same-file helper is followed in Python too.
#[test]
fn a_same_file_helper_is_followed_one_level() {
    let source = format!(
        "{HEAD}def describe(customer):\n    return f\"Phone: {{customer.phone}}\"\n\n\ndef call_out(session):\n    customer = session.query(Customer).first()\n{}",
        call("describe(customer)")
    );
    let inputs = inputs_of(&[("app/describe.py", &source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [personal(InputSource::DatabaseRead, "customer.phone")]
    );
}
