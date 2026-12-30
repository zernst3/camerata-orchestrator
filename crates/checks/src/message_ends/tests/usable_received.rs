//! How a message gets from the connection to the code that takes it apart.

use super::{repo, Seen};

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// A field that only one kind of message has is looked up before the code knows the kind.
#[test]
fn a_field_that_is_read_before_the_kind_is_known() {
    let server = |page: &str| {
        format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.send(JSON.stringify({{ type: \"page\", rows: 1{page} }}));\n  ws.send(JSON.stringify({{ type: \"users\", users: 1 }}));\n}});\n")
    };
    let page = |ahead: &str, users: &str| {
        format!("const ws = new WebSocket(\"/live\");\nws.onmessage = (event) => {{\n  const msg = JSON.parse(event.data);\n  {ahead}\n  switch (msg.type) {{\n    case \"page\": view.show(msg.rows); break;\n    case \"users\": list(msg.users{users}); break;\n  }}\n}};\nfunction find(id) {{ return panels[id]; }}\n")
    };
    let of = |page: &str, app: &str| repo(&[("server/live.js", page), ("web/live.js", app)]);
    let given = server(", view: 1");
    for ahead in [
        "const view = panels[msg.view];",
        "const view = find(msg.view);",
        "const { view: id } = msg;\n  const view = panels[id];",
        "const view = open(msg.view);",
    ] {
        let seen = of(&given, &page(ahead, ""));
        assert!(
            seen.found.differences.is_empty(),
            "{ahead} {:#?}",
            lines(&seen)
        );
        // No kind has it.
        let seen = of(&server(""), &page(ahead, ""));
        assert!(
            !seen.found.differences.is_empty(),
            "{ahead} {:#?}",
            lines(&seen)
        );
    }
    // This kind needs it: its own branch reads it, or the code fails before.
    for (ahead, users) in [
        ("const view = panels[msg.view];", ", msg.view"),
        ("const view = panels[msg.view.toFixed()];", ""),
    ] {
        let seen = of(&given, &page(ahead, users));
        assert_eq!(
            seen.found.differences.len(),
            1,
            "{ahead} {:#?}",
            lines(&seen)
        );
    }
}
