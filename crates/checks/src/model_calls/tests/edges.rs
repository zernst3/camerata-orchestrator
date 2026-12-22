//! The edges: clients made elsewhere, providers the class alone does not settle, literals that
//! are never copied, files that cannot be read, and determinism.

use super::*;
use crate::ai_app::registry::build_map;

#[test]
fn a_client_made_in_another_file_is_recognized_by_its_shape_with_the_provider_not_determined() {
    let found = sites(&[
        (
            "src/lib/openai.ts",
            "import OpenAI from 'openai';\nexport const openai = new OpenAI();\n",
        ),
        (
            "src/routes/chat.ts",
            "import { openai } from '../lib/openai';\nexport const chat = () => openai.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
        ),
        (
            "app/routes.py",
            "from .clients import llm\n\n\ndef chat():\n    return llm.messages.create(model='acme-sonnet-1', max_tokens=5, messages=[])\n",
        ),
    ]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let py = &found[0];
    assert_eq!(py.location().file.as_str(), "app/routes.py");
    assert_eq!(py.library, "anthropic");
    assert_eq!(py.model, literal("acme-sonnet-1"));
    let reason = py.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("another file"), "{reason}");
    let js = &found[1];
    assert_eq!(js.library, "openai");
    assert_eq!(js.model, literal("acme-chat-1"));
    assert!(js.provider.reason().is_some());
}

#[test]
fn a_shape_shared_by_two_sdks_names_both_libraries() {
    let site = one(
        "src/embed.ts",
        "import { client } from './client';\nclient.embeddings.create({ model: 'acme-embed-1', input: 'x' });\n",
    );
    assert_eq!(site.library, "@mistralai/mistralai or openai");
    assert_eq!(operation(&site), Some(Operation::Embedding));
}

#[test]
fn a_shape_without_a_visible_model_is_not_recognized_without_its_client() {
    none(
        "src/messages.ts",
        "import { client } from './client';\nclient.messages.create({ to: '+1', body: 'hi' });\nclient.chat.completions.create(params);\n",
    );
}

#[test]
fn a_client_with_its_own_base_url_or_a_hosted_client_leaves_the_provider_not_determined() {
    let found = sites(&[
        (
            "src/a.ts",
            "import OpenAI from 'openai';\nconst c = new OpenAI({ baseURL: 'https://llm.acme.example/v1' });\nc.chat.completions.create({ model: 'acme-1', messages: [] });\n",
        ),
        (
            "src/b.ts",
            "import { AzureOpenAI } from 'openai';\nconst c = new AzureOpenAI();\nc.chat.completions.create({ model: 'acme-1', messages: [] });\n",
        ),
        (
            "app/c.py",
            "from openai import OpenAI\nc = OpenAI(base_url='https://llm.acme.example/v1')\nc.chat.completions.create(model='acme-1', messages=[])\n",
        ),
    ]);
    assert_eq!(found.len(), 3);
    for site in &found {
        assert!(site.provider.reason().is_some(), "{site:#?}");
        assert_eq!(site.model, literal("acme-1"));
    }
}

#[test]
fn a_secret_shaped_or_overlong_literal_is_never_copied() {
    let key = "sk-acmeFAKEfakeFAKEfake0123456789";
    let long = "a".repeat(MAX_MODEL_ID_CHARS + 1);
    let source = format!(
        "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({{ model: '{key}' }});\nc.chat.completions.create({{ model: '{long}' }});\n"
    );
    let inv = inventory(&[("src/a.ts", source.as_str())]);
    let json = inv.map.to_json().unwrap();
    assert!(!json.contains(key), "{json}");
    assert!(!json.contains(&long));
    let reasons: Vec<String> = inv.map.call_sites().iter().map(model_reason).collect();
    assert!(reasons[0].contains("key or token"), "{reasons:?}");
    assert!(reasons[1].contains("longer than 128"), "{reasons:?}");
}

#[test]
fn literals_templates_and_variables_resolve_only_when_the_code_settles_them() {
    let found = sites(&[(
        "src/a.ts",
        r#"import OpenAI from "openai";
let mutableModel = "acme-1";
const c = new OpenAI();
c.chat.completions.create({ model: `acme-2`, messages: [] });
c.chat.completions.create({ model: `acme-${tier}`, messages: [] });
c.chat.completions.create({ model: mutableModel, messages: [] });
c.chat.completions.create({ model: pick(), messages: [] });
c.chat.completions.create(request);
c.chat.completions.create({ ...defaults, messages: [] });
function local() {
  const inner = "acme-3";
  return c.chat.completions.create({ model: inner, messages: [] });
}
"#,
    )]);
    assert_eq!(found.len(), 7, "{found:#?}");
    assert_eq!(found[0].model, literal("acme-2"));
    let reasons: Vec<String> = found[1..].iter().map(model_reason).collect();
    assert!(reasons[0].contains("template"), "{reasons:?}");
    assert!(reasons[1].contains("`mutableModel`"), "{reasons:?}");
    assert!(reasons[1].contains("not a constant"), "{reasons:?}");
    assert!(reasons[2].contains("computed"), "{reasons:?}");
    assert!(reasons[3].contains("built outside"), "{reasons:?}");
    assert!(reasons[4].contains("built outside"), "{reasons:?}");
    assert!(reasons[5].contains("inside the function"), "{reasons:?}");
}

#[test]
fn a_python_name_assigned_twice_at_module_level_is_not_a_constant() {
    let site = one(
        "app/a.py",
        "from openai import OpenAI\nMODEL = 'acme-1'\nMODEL = 'acme-2'\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n",
    );
    assert!(model_reason(&site).contains("more than once"));
}

#[test]
fn a_call_naming_no_model_says_the_library_default_applies() {
    let site = one(
        "app/a.py",
        "from langchain_openai import ChatOpenAI\nllm = ChatOpenAI(temperature=0)\n",
    );
    assert!(model_reason(&site).contains("names no model"));
}

#[test]
fn vercel_gateway_strings_and_provider_factories() {
    let found = sites(&[(
        "src/a.ts",
        r#"import { streamText } from "ai";
import { createOpenAI } from "@ai-sdk/openai";
const acme = createOpenAI({ apiKey: process.env.ACME_KEY });
streamText({ model: "anthropic/acme-opus-1", prompt: "hi" });
streamText({ model: acme("acme-chat-5"), prompt: "hi" });
"#,
    )]);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].model, literal("anthropic/acme-opus-1"));
    assert!(found[0].provider.reason().is_some());
    assert_eq!(provider(&found[1]), Some("openai"));
    assert_eq!(found[1].model, literal("acme-chat-5"));
}

#[test]
fn init_chat_model_takes_the_provider_from_the_keyword_or_the_prefix() {
    let found = sites(&[(
        "app/a.py",
        "from langchain.chat_models import init_chat_model\na = init_chat_model('anthropic:acme-opus-1')\nb = init_chat_model(model='acme-x')\n",
    )]);
    assert_eq!(provider(&found[0]), Some("anthropic"));
    assert_eq!(found[0].model, literal("anthropic:acme-opus-1"));
    assert!(found[1].provider.reason().is_some());
}

#[test]
fn callbacks_take_the_scope_of_the_call_they_are_passed_to() {
    let site = one(
        "server/app.js",
        r#"const OpenAI = require("openai");
const client = new OpenAI();
app.post("/chat", async (req, res) => {
  res.json(await client.chat.completions.create({ model: "acme-1", messages: [] }));
});
"#,
    );
    assert_eq!(
        site.location().scope,
        Scope::function([Scope::callback_segment("app.post", Some("/chat"))])
    );
}

#[test]
fn a_file_too_deeply_nested_to_read_is_named_with_the_reason_never_dropped() {
    let deep = format!(
        "import OpenAI from 'openai';\nconst x = {}1{};\n",
        "[".repeat(5000),
        "]".repeat(5000)
    );
    let deep_py = format!(
        "import openai\nx = {}1{}\n",
        "[".repeat(5000),
        "]".repeat(5000)
    );
    let inv = inventory(&[
        ("src/deep.ts", deep.as_str()),
        ("app/deep.py", deep_py.as_str()),
    ]);
    let unread: Vec<&str> = inv.unread.iter().map(|u| u.file.as_str()).collect();
    assert_eq!(unread, vec!["app/deep.py", "src/deep.ts"]);
    assert!(inv.unread[0].reason.as_str().contains("nested"));
}

#[test]
fn vendored_and_built_code_is_not_read() {
    let calls = "import OpenAI from 'openai';\nnew OpenAI().chat.completions.create({ model: 'acme-1' });\n";
    for path in [
        "node_modules/acme/index.js",
        "web/dist/app.js",
        "web/.next/server/chunk.js",
        "public/app.min.js",
        "types/openai.d.ts",
    ] {
        none(path, calls);
    }
    none(
        ".venv/lib/site-packages/acme/x.py",
        "import openai\nopenai.chat.completions.create(model='acme-1')\n",
    );
}

#[test]
fn the_same_files_in_any_order_give_the_same_map() {
    let a = (
        "src/a.ts",
        "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: 'acme-1' });\nc.embeddings.create({ model: 'acme-2' });\n",
    );
    let b = (
        "app/b.py",
        "import anthropic\nanthropic.Anthropic().messages.create(model='acme-3', max_tokens=1, messages=[])\n",
    );
    let one_way = inventory(&[a, b]).map.to_json().unwrap();
    let other_way = inventory(&[b, a]).map.to_json().unwrap();
    assert_eq!(one_way, other_way);
}

#[test]
fn the_registry_shape_finds_the_same_call_sites_as_the_entry_point() {
    let files = vec![(
        "src/a.ts".to_string(),
        "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: 'acme-1' });\n"
            .to_string(),
    )];
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    // The registry runs the prompt (#459), tools and stores (#460), inputs (#461) and call
    // context (#786) extractors after this one, as its slots order.
    let extractors: Vec<Box<dyn AiExtractor>> = vec![
        Box::new(ModelCallExtractor),
        Box::new(crate::ai_app::extractors::prompts::PromptExtractor),
        Box::new(crate::ai_app::extractors::tools_and_stores::ToolsAndStoresExtractor::default()),
        Box::new(crate::ai_app::extractors::inputs::InputsExtractor),
        Box::new(crate::ai_app::extractors::call_context::CallContextExtractor),
    ];
    let via_registry = build_map(&repo, &extractors).unwrap();
    let via_entry = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    // The entry point also states what the map does not read (#1132); the registry alone does not.
    assert_eq!(
        via_registry.coverage(),
        &crate::ai_app::inventory::Coverage::NotStated
    );
    let stated = via_registry.with_coverage(crate::model_calls::coverage::coverage_of(&repo));
    assert_eq!(stated, via_entry);
    assert_eq!(via_entry.call_sites().len(), 1);
}

#[test]
fn a_local_client_is_that_client_only_inside_its_function() {
    for (path, source) in [
        (
            "src/two.ts",
            r#"import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";
export function first() {
  const client = new OpenAI();
  return client.chat.completions.create({ model: "acme-chat-1", messages: [] });
}
export function second() {
  const client = new Anthropic();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}
"#,
        ),
        (
            "app/two.py",
            r#"from openai import OpenAI
from anthropic import Anthropic


def first():
    client = OpenAI()
    return client.chat.completions.create(model="acme-chat-1", messages=[])


def second():
    client = Anthropic()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])
"#,
        ),
    ] {
        let found = sites(&[(path, source)]);
        let got: Vec<Option<&str>> = found.iter().map(provider).collect();
        assert_eq!(got, vec![Some("openai"), Some("anthropic")], "{path}");
    }
}

#[test]
fn a_client_from_a_local_helper_stays_open_to_the_shape_rule() {
    let found = sites(&[
        (
            "app/a.py",
            "def make():\n    return object()\n\n\nclient = make()\nclient.chat.completions.create(model='acme-chat-1', messages=[])\n",
        ),
        (
            "src/a.ts",
            "class Wrapper {}\nconst client = new Wrapper();\nclient.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
        ),
    ]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().all(|s| s.provider.reason().is_some()));
}

#[test]
fn a_stopped_reader_names_every_file_of_its_group_unread() {
    let a = ("src/a.ts".to_string(), String::new());
    let b = ("app/b.py".to_string(), String::new());
    let (found, unread) = super::super::stopped(&[&a, &b]);
    assert!(found.is_empty());
    let files: Vec<&str> = unread.iter().map(|u| u.file.as_str()).collect();
    assert_eq!(files, vec!["src/a.ts", "app/b.py"]);
    assert!(unread[0].reason.as_str().contains("stopped unexpectedly"));
}
