//! "Not read: tools given to a model through ..": only where something is given to a model.

use super::compare_ecma::compared;

/// The libraries named as not read.
fn named(file: &str, source: &str) -> Vec<String> {
    let found = compared(&[(file, source)]);
    let reasons = found.not_read.iter().map(|one| one.reason.clone());
    let through = reasons.filter(|reason| reason.contains("given to a model through"));
    through.collect()
}

const TOOL: &str = r#"{ name: "book_berth", description: "d" }"#;

#[test]
fn a_field_called_tools_gives_nothing_to_a_model() {
    for code in [
        "import { z } from \"zod\";\nexport const agent = z.object({ name: z.string(), tools: z.array(z.string()) });",
        "import { useState } from \"react\";\nexport const useMcp = () => useState({ servers: {}, tools: [] });",
        "import { pgTable, jsonb } from \"drizzle-orm/pg-core\";\nexport const messages = pgTable(\"messages\", { model: text(\"model\"), tools: jsonb(\"tools\") });",
        "import { saveMessage } from \"@/store/messages\";\nexport const keep = (id, tools) => saveMessage(id, { tools });",
    ] {
        assert_eq!(named("src/a.ts", code), Vec::<String>::new(), "{code}");
    }
    for code in [
        "from dataclasses import replace\n\ndef keep(config, old):\n    return replace(config, tools=old.tools)\n",
        "import structlog\n\nLOG = structlog.get_logger()\n\ndef keep(tools):\n    LOG.info(\"d\", tools=tools)\n",
        "from functools import partial\n\ndef send(messages, tools):\n    return tools\n\ndef keep(tools):\n    return partial(send, tools=tools)\n",
    ] {
        assert_eq!(named("a.py", code), Vec::<String>::new(), "{code}");
    }
}

#[test]
fn a_package_that_asks_a_model_is_named() {
    let code = format!("import {{ Agent }} from \"some-agents\";\nexport const agent = new Agent({{ name: \"a\", tools: [{TOOL}] }});");
    assert!(named("src/a.ts", &code)[0].contains("`some-agents`"));
    let code = "from groq import Groq\n\nclient = Groq()\n\ndef ask(messages, tools):\n    return client.chat.completions.create(messages=messages, tools=tools)\n";
    assert!(named("a.py", code)[0].contains("`groq`"));
    // The function that is called in the end counts.
    let code = "import asyncio\nfrom groq import Groq\n\nclient = Groq()\n\nasync def ask(messages, tools):\n    return await asyncio.to_thread(client.chat.completions.create, messages=messages, tools=tools)\n";
    assert!(named("a.py", code)[0].contains("`groq`"));
}
