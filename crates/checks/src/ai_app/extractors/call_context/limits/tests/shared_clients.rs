//! A client made in another place than the call: a helper, a class, another file.

use super::{one, one_of, table};

const CALL: &str = "openai.chat.completions.create({ model: \"gpt-4o\", messages: [] })";

#[test]
fn a_client_from_another_file_is_followed_one_step() {
    let ask = |import: &str| format!("{import}\nexport const ask = () => {CALL};\n");
    let shared =
        "import OpenAI from \"openai\";\nexport const openai = new OpenAI({ timeout: 9000 });\n";
    let cases: Vec<(&str, String, &str, &str, &str)> = vec![
        ("a named import", ask("import { openai } from \"./lib/openai\";"), "src/lib/openai.ts", shared, "none / set:src/lib/openai.ts:2 / n/a"),
        ("an alias path", ask("import { openai } from \"@/lib/openai\";"), "src/lib/openai.ts", shared, "none / set:src/lib/openai.ts:2 / n/a"),
        ("an index file", ask("import { openai } from \"./lib/openai\";"), "src/lib/openai/index.ts", shared, "none / set:src/lib/openai/index.ts:2 / n/a"),
        ("a default export", ask("import openai from \"./lib/openai\";"), "src/lib/openai.ts", "import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport default client;\n", "none / library / n/a"),
        ("a client that goes to a gateway", ask("import { openai } from \"./lib/openai\";"), "src/lib/openai.ts", "import OpenAI from \"openai\";\nexport const openai = new OpenAI({ baseURL: process.env.GATEWAY });\n", "open / library / n/a"),
        ("a wrapper of its own", ask("import { openai } from \"./lib/openai\";"), "src/lib/openai.ts", "import OpenAI from \"openai\";\nconst raw = new OpenAI();\nexport const openai = withLimits(raw);\n", "open / open / n/a"),
        ("a name that is not there", ask("import { openai } from \"./lib/openai\";"), "src/lib/openai.ts", "export const other = 1;\n", "open / open / n/a"),
        ("a file that is not there", ask("import { openai } from \"./lib/openai\";"), "src/lib/other.ts", shared, "open / open / n/a"),
        ("a package", ask("import { openai } from \"@acme/clients\";"), "src/lib/openai.ts", shared, "open / open / n/a"),
    ];
    let mut wrong = Vec::new();
    for (name, call, path, source, want) in &cases {
        let got = one_of(&[("src/ask.ts", call.as_str()), (path, source)]);
        if got != *want {
            wrong.push(format!("{name}: want [{want}], got [{got}]"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Two files an import could mean: neither is taken.
#[test]
fn an_import_two_files_could_answer_is_open() {
    let shared = "import OpenAI from \"openai\";\nexport const openai = new OpenAI();\n";
    assert_eq!(
        one_of(&[
            ("apps/web/ask.ts", format!("import {{ openai }} from \"@/lib/openai\";\nexport const ask = () => {CALL};\n").as_str()),
            ("apps/web/lib/openai.ts", shared),
            ("apps/admin/lib/openai.ts", shared),
        ]),
        "open / open / n/a"
    );
}

#[test]
fn a_python_client_from_another_module_is_followed() {
    let ask = |import: &str| {
        format!("{import}\ndef ask(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=5)\n")
    };
    for import in ["from app.llm import client", "from .llm import client"] {
        assert_eq!(
            one_of(&[
                ("app/ask.py", ask(import).as_str()),
                (
                    "app/llm.py",
                    "from openai import OpenAI\nclient = OpenAI(timeout=None)\n"
                ),
            ]),
            "set:3 / off:app/llm.py:2 / n/a",
            "{import}"
        );
    }
}

#[test]
fn a_client_from_a_helper_a_class_or_a_cache_is_followed() {
    table(
        "src/ask.ts",
        &[
            (
                "a helper that makes it",
                "import OpenAI from \"openai\";\nfunction getClient() {\n  return new OpenAI({ timeout: 9000 });\n}\nexport const ask = () => getClient().chat.completions.create({ model: \"gpt-4o\", messages: [] });\n",
                "none / set:3 / n/a",
            ),
            (
                "a helper's result in a variable",
                "import OpenAI from \"openai\";\nconst getClient = () => new OpenAI({ timeout: 9000 });\nexport const ask = () => {\n  const c = getClient();\n  return c.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n};\n",
                "none / set:2 / n/a",
            ),
            (
                "a class field",
                "import OpenAI from \"openai\";\nexport class Bot {\n  client = new OpenAI({ timeout: 9000 });\n  ask() {\n    return this.client.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n  }\n}\n",
                "none / set:3 / n/a",
            ),
            (
                "a constructor",
                "import OpenAI from \"openai\";\nexport class Bot {\n  constructor() {\n    this.client = new OpenAI({ timeout: 9000 });\n  }\n  ask() {\n    return this.client.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n  }\n}\n",
                "none / set:4 / n/a",
            ),
            (
                "a cached client",
                "import OpenAI from \"openai\";\nconst openai = globalThis.openai ?? new OpenAI({ timeout: 9000 });\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n",
                "none / set:2 / n/a",
            ),
            (
                "made later",
                "import OpenAI from \"openai\";\nlet openai = null;\nexport const ask = () => {\n  if (!openai) openai = new OpenAI({ timeout: 9000 });\n  return openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n};\n",
                "none / set:4 / n/a",
            ),
            (
                "made where it is used",
                "import OpenAI from \"openai\";\nexport const ask = () => new OpenAI({ timeout: 9000 }).chat.completions.create({ model: \"gpt-4o\", messages: [] });\n",
                "none / set:2 / n/a",
            ),
            (
                "handed in by the caller",
                "import OpenAI from \"openai\";\nexport const ask = (openai: OpenAI) => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n",
                "open / open / n/a",
            ),
        ],
    );
}

/// A client that is one of two: the limits hold only when both have them.
#[test]
fn two_clients_that_disagree_are_open() {
    let source = |second: &str| {
        format!("from openai import OpenAI\nif FAST:\n    client = OpenAI(timeout=5)\nelse:\n    client = OpenAI({second})\ndef ask(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=5)\n")
    };
    assert_eq!(
        one("app/ask.py", &source("timeout=50")),
        "set:7 / set:3 / n/a"
    );
    assert_eq!(one("app/ask.py", &source("")), "set:7 / set:3 / n/a");
    assert_eq!(
        one("app/ask.py", &source("timeout=None")),
        "set:7 / open / n/a"
    );
}

/// `import openai` itself is the client in Python.
#[test]
fn the_python_module_as_a_client_has_the_default() {
    assert_eq!(
        one(
            "app/ask.py",
            "import openai\ndef ask(q):\n    return openai.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=5)\n"
        ),
        "set:3 / library / n/a"
    );
}

/// A helper in another file that makes the client once and keeps it.
#[test]
fn a_helper_of_another_file_that_keeps_its_client_is_followed() {
    let kept = "import OpenAI from \"openai\";\nlet kept: OpenAI | null = null;\nexport function getClient(): OpenAI {\n  if (!kept) {\n    kept = new OpenAI({ timeout: 9000 });\n  }\n  return kept;\n}\n";
    let arrow = "import OpenAI from \"openai\";\nexport const getClient = () => new OpenAI({ timeout: 9000 });\n";
    let ask = "import { getClient } from \"./client\";\nexport const ask = () => {\n  const openai = getClient();\n  return openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n};\n";
    for (source, line) in [(kept, 5), (arrow, 2)] {
        assert_eq!(
            one_of(&[("src/ask.ts", ask), ("src/client.ts", source)]),
            format!("none / set:src/client.ts:{line} / n/a")
        );
    }
}

/// Plain Node and Express code loads its libraries with `require` (review of PR 1746).
#[test]
fn a_library_loaded_with_require_is_an_import() {
    for load in [
        "const OpenAI = require(\"openai\");",
        "const { OpenAI } = require(\"openai\");",
        "const OpenAI = require(\"openai\").default;",
    ] {
        for (options, want) in [
            ("", "none / library / n/a"),
            (", max_tokens: 5", "set:5 / library / n/a"),
        ] {
            assert_eq!(
                super::one(
                    "server.js",
                    &format!("const express = require(\"express\");\n{load}\nconst openai = new OpenAI();\nconst app = express();\napp.post(\"/ask\", async (req, res) => res.json(await openai.chat.completions.create({{ model: \"gpt-4o\", messages: req.body.messages{options} }})));\n")
                ),
                want,
                "{load} {options}"
            );
        }
    }
    let shared = "const OpenAI = require(\"openai\");\nconst openai = new OpenAI({ timeout: 9000 });\nmodule.exports = { openai };\n";
    let ask = "const { openai } = require(\"./openai\");\nexports.ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n";
    let found = super::one_of(&[("lib/openai.js", shared), ("lib/ask.js", ask)]);
    // `module.exports` is not followed: the time limit is open there, never reported.
    assert!(
        found.starts_with("none / ") && !found.contains("/ none"),
        "{found}"
    );
}
