//! Cases found reviewing the first build, each pinned so it stays fixed.

use super::*;

/// Flask's `session` is the user's cookie session, read off the request: not a database row.
#[test]
fn the_flask_session_is_not_a_database_read() {
    let source = "from flask import Flask, session\nfrom openai import OpenAI\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n@app.post(\"/s\")\ndef s():\n    name = session.get(\"display_name\")\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": f\"Greet {name}\"}],\n    )\n";
    let inputs = inputs_of(&[("app/s.py", source)]);
    assert_eq!(summary(&inputs), [input(InputSource::RequestField, "name")]);
}
