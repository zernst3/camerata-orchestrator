//! Round 1 review of PR 823, client recognition: a variable that holds clients of two SDKs
//! (finding 2), the table's provenance (finding 5), Anthropic's hosted clients (finding 6) and
//! the raw and streaming response wrappers (finding 8). Each test failed on the round 1 code.

use super::*;
use crate::model_calls::table::{self, Checked, SdkLang};

// ── Finding 2: clients of more than one SDK in one variable ─────────────────────────────────

#[test]
fn f2_python_a_variable_holding_two_sdks_clients_keeps_the_call_with_the_provider_open() {
    let site = one(
        "app/switch.py",
        r#"from openai import OpenAI
from anthropic import Anthropic

if provider == "openai":
    client = OpenAI()
else:
    client = Anthropic()
client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])
"#,
    );
    assert_eq!(site.library, "anthropic");
    assert_eq!(site.model, literal("acme-sonnet-1"));
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("more than one SDK"), "{reason}");
}

#[test]
fn f2_python_the_order_of_the_branches_does_not_matter() {
    let site = one(
        "app/switch.py",
        r#"from openai import OpenAI
from anthropic import Anthropic


def reply(provider):
    if provider == "anthropic":
        client = Anthropic()
    else:
        client = OpenAI()
    return client.chat.completions.create(model="acme-chat-1", messages=[])
"#,
    );
    assert_eq!(site.library, "openai");
    assert!(site.provider.reason().is_some(), "{site:#?}");
}

#[test]
fn f2_javascript_a_variable_holding_two_sdks_clients_keeps_the_call() {
    let site = one(
        "src/switch.ts",
        r#"import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";
let client;
if (process.env.ACME_PROVIDER === "openai") client = new OpenAI();
else client = new Anthropic();
client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
"#,
    );
    assert_eq!(site.library, "@anthropic-ai/sdk");
    assert_eq!(site.model, literal("acme-sonnet-1"));
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("more than one SDK"), "{reason}");
}

#[test]
fn f2_a_method_both_sdks_have_names_both_libraries() {
    let site = one(
        "app/switch.py",
        r#"from openai import OpenAI
from anthropic import Anthropic

if FLAG:
    client = OpenAI()
else:
    client = Anthropic()
client.completions.create(model="acme-1", prompt="hi")
"#,
    );
    assert_eq!(site.library, "anthropic or openai");
    assert!(site.provider.reason().is_some());
}

#[test]
fn f2_twin_two_clients_of_one_sdk_keep_the_provider() {
    for (path, source) in [
        (
            "app/twice.py",
            "from openai import OpenAI\nif FLAG:\n    client = OpenAI()\nelse:\n    client = OpenAI(timeout=5)\nclient.chat.completions.create(model='acme-chat-1', messages=[])\n",
        ),
        (
            "src/twice.ts",
            "import OpenAI from 'openai';\nlet client;\nif (FLAG) client = new OpenAI();\nelse client = new OpenAI({ timeout: 5 });\nclient.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
        ),
    ] {
        let site = one(path, source);
        assert_eq!(provider(&site), Some("openai"), "{path}");
    }
}

// ── Finding 5: every fetched row cites its own package ──────────────────────────────────────

/// The folder a provider package's own page sits in, for the JavaScript wrapper packages.
fn own_folder(module: &str) -> Option<String> {
    if let Some(name) = module.strip_prefix("@ai-sdk/") {
        return Some(format!("/packages/{name}/"));
    }
    module
        .strip_prefix("@langchain/")
        .map(|name| format!("/langchain-{name}/"))
}

#[test]
fn f5_each_vercel_and_langchain_javascript_row_is_checked_against_its_own_package() {
    let mut rows = 0;
    for sdk in table::sdks_for(SdkLang::Ecma) {
        let Some(folder) = own_folder(sdk.modules[0]) else {
            continue;
        };
        rows += 1;
        if let Checked::Fetched { source, .. } = sdk.checked {
            assert!(
                source.contains(&folder),
                "{}: fetched from {source}, not its own package ({folder})",
                sdk.modules[0]
            );
        }
    }
    assert_eq!(
        rows, 10,
        "anti-vacuity: the six Vercel rows (four provider packages, `@ai-sdk/rsc`, #1069, and \
         `@ai-sdk/openai-compatible`, #723) and four LangChain rows"
    );
}

#[test]
fn f5_the_vercel_google_package_current_factory_is_recognized() {
    let site = one(
        "src/a.ts",
        r#"import { generateText } from "ai";
import { createGoogle } from "@ai-sdk/google";
const acme = createGoogle({ apiKey: process.env.ACME_KEY });
generateText({ model: acme("acme-flash-1"), prompt: "hi" });
"#,
    );
    assert_eq!(provider(&site), Some("google"));
    assert_eq!(site.model, literal("acme-flash-1"));
}

// ── Finding 6: Anthropic's clients on the customer's own cloud ──────────────────────────────

#[test]
fn f6_python_anthropic_cloud_clients_are_call_sites_with_the_provider_open() {
    for class in [
        "AnthropicBedrock",
        "AsyncAnthropicBedrock",
        "AnthropicVertex",
        "AsyncAnthropicVertex",
        "AnthropicBedrockMantle",
        "AsyncAnthropicBedrockMantle",
        "AnthropicAWS",
        "AsyncAnthropicAWS",
        "AnthropicFoundry",
        "AsyncAnthropicFoundry",
        "AnthropicGoogleCloud",
        "AsyncAnthropicGoogleCloud",
    ] {
        let source = format!(
            "from anthropic import {class}\nclient = {class}()\nclient.messages.create(model='acme-sonnet-1', max_tokens=5, messages=[])\n"
        );
        let site = one("app/cloud.py", &source);
        assert_eq!(site.library, "anthropic", "{class}");
        assert_eq!(site.model, literal("acme-sonnet-1"), "{class}");
        let reason = site.provider.reason().expect("provider not determined");
        assert!(reason.as_str().contains(class), "{class}: {reason}");
    }
}

#[test]
fn f6_python_twin_the_same_class_from_another_module_is_not_a_call_site() {
    none(
        "app/cloud.py",
        "from acme_cloud import AnthropicBedrock\nclient = AnthropicBedrock()\nclient.messages.create(model='acme-sonnet-1', max_tokens=5, messages=[])\n",
    );
}

#[test]
fn f6_javascript_bedrock_and_vertex_clients_are_call_sites_with_the_provider_open() {
    for (module, class) in [
        ("@anthropic-ai/bedrock-sdk", "AnthropicBedrock"),
        ("@anthropic-ai/vertex-sdk", "AnthropicVertex"),
    ] {
        for import in [
            format!("import {{ {class} }} from '{module}';"),
            format!("import {class} from '{module}';"),
        ] {
            let source = format!(
                "{import}\nconst client = new {class}();\nclient.messages.create({{ model: 'acme-sonnet-1', max_tokens: 5, messages: [] }});\n"
            );
            let site = one("src/cloud.ts", &source);
            assert_eq!(site.library, module);
            assert_eq!(site.model, literal("acme-sonnet-1"));
            let reason = site.provider.reason().expect("provider not determined");
            assert!(reason.as_str().contains(class), "{reason}");
        }
    }
}

#[test]
fn f6_javascript_twin_the_same_class_from_a_local_module_is_not_a_call_site() {
    none(
        "src/cloud.ts",
        "import { AnthropicBedrock } from './local-bedrock';\nconst client = new AnthropicBedrock();\nclient.messages.create({ model: 'acme-sonnet-1', max_tokens: 5, messages: [] });\n",
    );
}

// ── Finding 8: the raw and streaming response wrappers ──────────────────────────────────────

#[test]
fn f8_python_raw_and_streaming_response_calls_are_call_sites() {
    let found = sites(&[(
        "app/raw.py",
        r#"from openai import OpenAI
from anthropic import Anthropic
from .clients import shared

oa = OpenAI()
an = Anthropic()
oa.chat.completions.with_raw_response.create(model="acme-chat-1", messages=[])
an.messages.with_streaming_response.create(model="acme-sonnet-1", max_tokens=5, messages=[])
shared.responses.with_raw_response.create(model="acme-r-1", input="hi")
"#,
    )]);
    let got: Vec<(&str, ModelId)> = found
        .iter()
        .map(|s| (s.library.as_str(), s.model.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("openai", literal("acme-chat-1")),
            ("anthropic", literal("acme-sonnet-1")),
            ("openai", literal("acme-r-1")),
        ]
    );
    assert_eq!(provider(&found[0]), Some("openai"));
    assert_eq!(provider(&found[1]), Some("anthropic"));
}

#[test]
fn f8_python_twin_a_raw_response_call_outside_the_table_is_not_a_call_site() {
    none(
        "app/raw.py",
        "from openai import OpenAI\noa = OpenAI()\noa.chat.completions.with_raw_response.retrieve('acme-id')\n",
    );
}

#[test]
fn f5_every_row_and_page_names_how_it_was_checked() {
    let check = |checked: &Checked, row: &str| match checked {
        Checked::Fetched { date, source } => {
            assert!(table::CHECK_DATES.contains(date), "{row}: {date}");
            assert!(source.starts_with("https://github.com/"), "{row}: {source}");
        }
        Checked::NotFetched { date, reason } => {
            assert!(table::CHECK_DATES.contains(date), "{row}: {date}");
            assert!(reason.len() > 20, "{row}: {reason}");
        }
    };
    for sdk in table::sdks() {
        check(&sdk.checked, sdk.modules[0]);
        for page in sdk.also {
            check(page, sdk.modules[0]);
        }
    }
    let keys = &table::LANGCHAIN_PROVIDER_KEYS;
    check(&keys.checked, "LangChain provider keys");
    assert!(
        matches!(keys.checked, Checked::Fetched { source, .. } if source.ends_with("chat_models/base.py"))
    );
    let mapped: Vec<(&str, &str)> = keys
        .keys
        .iter()
        .filter_map(|(key, provider)| provider.map(|p| (*key, p)))
        .collect();
    assert_eq!(
        mapped,
        vec![
            ("anthropic", "anthropic"),
            ("google_genai", "google"),
            ("mistralai", "mistral"),
            ("openai", "openai"),
        ]
    );
}

#[test]
fn f8_python_response_wrappers_on_a_module_client_and_an_inline_client() {
    let found = sites(&[(
        "app/more.py",
        "import openai\nfrom openai import OpenAI\nopenai.chat.completions.with_raw_response.create(model='acme-chat-2', messages=[])\nOpenAI().embeddings.with_streaming_response.create(model='acme-embed-1', input='hi')\n",
    )]);
    let got: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(got, vec![Some("acme-chat-2"), Some("acme-embed-1")]);
    assert!(
        found.iter().all(|s| provider(s) == Some("openai")),
        "{found:#?}"
    );
}
