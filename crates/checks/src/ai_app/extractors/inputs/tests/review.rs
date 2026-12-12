//! Cases found reviewing the first build, each pinned so it stays fixed.

use super::*;

/// Flask's `session` is the user's cookie session, read off the request: not a database row.
#[test]
fn the_flask_session_is_not_a_database_read() {
    let source = "from flask import Flask, session\nfrom openai import OpenAI\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n@app.post(\"/s\")\ndef s():\n    name = session.get(\"display_name\")\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": f\"Greet {name}\"}],\n    )\n";
    let inputs = inputs_of(&[("app/s.py", source)]);
    assert_eq!(summary(&inputs), [input(InputSource::RequestField, "name")]);
}

/// A value FastAPI injects with `Depends(...)` is not from the request: it is a value from
/// outside the function, not traced.
#[test]
fn an_injected_dependency_is_not_request_input() {
    let source = "from fastapi import Depends, FastAPI\nfrom openai import OpenAI\n\napp = FastAPI()\nclient = OpenAI()\n\n\n@app.post(\"/greet\")\ndef greet(persona: str = Depends(load_persona)):\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"system\", \"content\": persona}],\n    )\n";
    let inputs = inputs_of(&[("app/greet.py", source)]);
    assert_not_traced(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::Unknown, "persona")]);
}

/// A form's `file` field is an uploaded file; a JSON body's `file` field is a request field.
#[test]
fn a_form_file_is_an_upload_and_a_json_file_field_is_not() {
    let form = "import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function POST(req) {\n  const form = await req.formData();\n  const doc = form.get(\"file\");\n  return client.chat.completions.create({\n    model: \"acme-chat-small-1\",\n    messages: [{ role: \"user\", content: `Summarize ${doc}` }],\n  });\n}\n";
    let inputs = inputs_of(&[("src/form.ts", form)]);
    assert_complete(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::UploadedFile, "doc")]);

    let json = form
        .replace("req.formData()", "req.json()")
        .replace("form.get(\"file\")", "form.file");
    let inputs = inputs_of(&[("src/json.ts", &json)]);
    assert_complete(&inputs);
    assert_eq!(summary(&inputs), [input(InputSource::RequestField, "doc")]);
}

/// A constant is the app's own text: no hint, whatever its name (#461 AC4).
#[test]
fn a_constant_named_like_personal_data_has_no_hint() {
    let source = "import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst SUPPORT_EMAIL = \"help@acme.example\";\nexport async function f() {\n  return client.chat.completions.create({\n    model: \"acme-chat-small-1\",\n    messages: [{ role: \"system\", content: `Write to ${SUPPORT_EMAIL}.` }],\n  });\n}\n";
    let inputs = inputs_of(&[("src/f.ts", source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [input(InputSource::Constant, "SUPPORT_EMAIL")]
    );
}

/// The hint reads the field a value was taken from, not only the name it was given.
#[test]
fn a_renamed_email_field_keeps_the_hint() {
    let source = "import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function POST(req) {\n  const { email: contact } = req.body;\n  return client.chat.completions.create({\n    model: \"acme-chat-small-1\",\n    messages: [{ role: \"user\", content: `Reply to ${contact}` }],\n  });\n}\n";
    let inputs = inputs_of(&[("src/f.ts", source)]);
    assert_complete(&inputs);
    assert_eq!(
        summary(&inputs),
        [personal(InputSource::RequestField, "contact")]
    );
}
