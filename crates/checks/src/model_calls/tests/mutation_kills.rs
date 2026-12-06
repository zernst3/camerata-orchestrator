//! Tests written against the survivors of the targeted mutation run on `model_calls`
//! (docs/MUTATION_TESTING.md). Each one pins a behaviour the first tests left open: how
//! `require` destructuring binds, which constructions are SDK clients, where a stored client is
//! visible, how options objects and constants are read, and where the constant-hop limit sits.

use super::*;

/// `n + 1` constants in a chain, `C0` holding `value`, as JavaScript source lines. A resolved
/// chain is named by `C0`, the constant whose value is written in the code.
fn ecma_chain(n: usize, value: &str) -> String {
    let mut out = format!("const C0 = {value};\n");
    for i in 1..=n {
        out.push_str(&format!("const C{i} = C{};\n", i - 1));
    }
    out
}

// ── require and import bindings ─────────────────────────────────────────────────────────────

#[test]
fn a_renamed_require_destructuring_binds_the_client_class() {
    let site = one(
        "src/chat.js",
        "const { OpenAI: Client } = require('openai');\nconst client = new Client();\nclient.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
    );
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-chat-1"));
}

#[test]
fn a_local_function_given_a_package_name_is_not_a_require() {
    // `makeClient("openai")` is not `require("openai")`: the client is the helper's, so the call
    // is recognized by its shape alone and its provider is not settled.
    let site = one(
        "src/chat.js",
        "const client = makeClient('openai');\nclient.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
    );
    assert_eq!(site.model, literal("acme-chat-1"));
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("another file"), "{reason}");
}

#[test]
fn a_whole_module_require_is_not_a_named_client_class() {
    // `@google/genai` has no default export: `new` on the module object is no client.
    none(
        "src/gen.js",
        "const genai = require('@google/genai');\nconst client = new genai();\nclient.models.generateContent({ model: 'acme-flash-1', contents: 'x' });\n",
    );
}

#[test]
fn a_method_on_the_sdk_module_itself_is_not_a_call() {
    none(
        "src/chat.ts",
        "import * as mistral from '@mistralai/mistralai';\nmistral.chat.complete({ model: 'acme-small-1', messages: [] });\n",
    );
}

#[test]
fn an_imported_class_that_is_no_sdk_client_hides_a_model_shaped_call() {
    // A messaging client's `messages.create` that happens to carry a `model` field is the
    // messaging library's call, not a model call.
    none(
        "src/notify.ts",
        "import { Courier } from 'acme-courier';\nconst courier = new Courier();\ncourier.messages.create({ model: 'acme-template-1', to: 'x' });\n",
    );
}

// ── Where a stored client is visible ────────────────────────────────────────────────────────

#[test]
fn a_client_assigned_to_this_in_the_constructor_serves_the_other_methods() {
    let site = one(
        "src/assistant.ts",
        "import Anthropic from '@anthropic-ai/sdk';\nexport class Assistant {\n  constructor() {\n    this.client = new Anthropic();\n  }\n  reply() {\n    return this.client.messages.create({ model: 'acme-sonnet-1', max_tokens: 5, messages: [] });\n  }\n}\n",
    );
    assert_eq!(site.library, "@anthropic-ai/sdk");
    assert_eq!(provider(&site), Some("anthropic"));
}

// ── Options objects ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_request_held_in_a_module_constant_resolves_through_it() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nconst REQUEST = { model: 'acme-chat-1', messages: [] };\nopenai.chat.completions.create(REQUEST);\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "REQUEST.model".into(),
            value: "acme-chat-1".into()
        }
    );
}

#[test]
fn a_request_from_a_constant_that_is_no_object_is_built_elsewhere() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nconst REQUEST = buildRequest();\nopenai.chat.completions.create(REQUEST);\n",
    );
    assert!(
        model_reason(&site).contains("built outside"),
        "{}",
        model_reason(&site)
    );
}

#[test]
fn a_shorthand_base_url_option_leaves_the_provider_open() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst baseURL = 'https://llm.acme.example/v1';\nconst openai = new OpenAI({ baseURL });\nopenai.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
    );
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("base URL"), "{reason}");
}

#[test]
fn a_shorthand_model_option_names_the_constant_that_holds_the_value() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nconst model = 'acme-chat-1';\nconst REQUEST = { model, messages: [] };\nopenai.chat.completions.create(REQUEST);\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "model".into(),
            value: "acme-chat-1".into()
        }
    );
}

// ── Module variables and calls in the model position ────────────────────────────────────────

#[test]
fn a_var_at_module_level_is_a_variable_not_an_undefined_name() {
    let site = one(
        "src/chat.js",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nvar MODEL = 'acme-chat-1';\nopenai.chat.completions.create({ model: MODEL, messages: [] });\n",
    );
    assert!(
        model_reason(&site).contains("not a constant"),
        "{}",
        model_reason(&site)
    );
}

#[test]
fn a_deno_environment_read_with_no_default_names_its_variable() {
    let site = one(
        "supabase/functions/chat/index.ts",
        "import OpenAI from 'npm:openai';\nconst openai = new OpenAI();\nopenai.chat.completions.create({ model: Deno.env.get('ACME_CHAT_MODEL'), messages: [] });\n",
    );
    assert!(
        model_reason(&site).contains("environment variable `ACME_CHAT_MODEL`"),
        "{}",
        model_reason(&site)
    );
}

#[test]
fn a_model_returned_by_a_local_function_is_computed() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nopenai.chat.completions.create({ model: pickModel('chat'), messages: [] });\n",
    );
    assert!(
        model_reason(&site).contains("computed at runtime"),
        "{}",
        model_reason(&site)
    );
}

// ── The Vercel AI SDK model value ───────────────────────────────────────────────────────────

#[test]
fn a_gateway_string_says_the_gateway_chooses_the_provider() {
    let site = one(
        "src/chat.ts",
        "import { generateText } from 'ai';\nawait generateText({ model: 'anthropic/acme-sonnet-1', prompt: 'x' });\n",
    );
    assert_eq!(site.model, literal("anthropic/acme-sonnet-1"));
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("gateway"), "{reason}");
}

#[test]
fn a_provider_model_held_in_a_constant_keeps_its_provider() {
    let site = one(
        "src/chat.ts",
        "import { generateText } from 'ai';\nimport { anthropic } from '@ai-sdk/anthropic';\nconst MODEL = anthropic('acme-sonnet-1');\nawait generateText({ model: MODEL, prompt: 'x' });\n",
    );
    assert_eq!(provider(&site), Some("anthropic"));
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-sonnet-1".into()
        }
    );
}

#[test]
fn a_parameter_that_shadows_a_provider_model_constant_is_the_parameter() {
    let site = one(
        "src/chat.ts",
        "import { generateText } from 'ai';\nimport { anthropic } from '@ai-sdk/anthropic';\nconst MODEL = anthropic('acme-sonnet-1');\nexport function reply(MODEL) {\n  return generateText({ model: MODEL, prompt: 'x' });\n}\n",
    );
    assert!(
        model_reason(&site).contains("parameter `MODEL`"),
        "{}",
        model_reason(&site)
    );
}

// ── The constant-hop limit ──────────────────────────────────────────────────────────────────

#[test]
fn a_chain_of_eight_constants_resolves_and_nine_do_not() {
    let call = "import OpenAI from 'openai';\nconst openai = new OpenAI();\n";
    let resolved = one(
        "src/chat.ts",
        &format!(
            "{call}{}openai.chat.completions.create({{ model: C7, messages: [] }});\n",
            ecma_chain(7, "'acme-chat-1'")
        ),
    );
    assert_eq!(
        resolved.model,
        ModelId::FromConstant {
            name: "C0".into(),
            value: "acme-chat-1".into()
        }
    );
    let too_deep = one(
        "src/chat.ts",
        &format!(
            "{call}{}openai.chat.completions.create({{ model: C8, messages: [] }});\n",
            ecma_chain(8, "'acme-chat-1'")
        ),
    );
    assert!(
        model_reason(&too_deep).contains("more than 8 constants"),
        "{}",
        model_reason(&too_deep)
    );
}

#[test]
fn an_environment_default_counts_its_constants_toward_the_limit() {
    let call = "import OpenAI from 'openai';\nconst openai = new OpenAI();\n";
    let resolved = one(
        "src/chat.ts",
        &format!(
            "{call}{}openai.chat.completions.create({{ model: process.env.ACME_MODEL ?? C6, messages: [] }});\n",
            ecma_chain(6, "'acme-chat-1'")
        ),
    );
    assert_eq!(
        resolved.model,
        ModelId::EnvironmentDefault {
            variable: "ACME_MODEL".into(),
            default: "acme-chat-1".into()
        }
    );
    let too_deep = one(
        "src/chat.ts",
        &format!(
            "{call}{}openai.chat.completions.create({{ model: process.env.ACME_MODEL ?? C7, messages: [] }});\n",
            ecma_chain(7, "'acme-chat-1'")
        ),
    );
    assert!(model_reason(&too_deep).contains("ACME_MODEL"));
}

#[test]
fn a_provider_model_chain_of_eight_constants_resolves_and_nine_do_not() {
    let head = "import { generateText } from 'ai';\nimport { openai } from '@ai-sdk/openai';\n";
    let resolved = one(
        "src/chat.ts",
        &format!(
            "{head}{}await generateText({{ model: C7, prompt: 'x' }});\n",
            ecma_chain(7, "openai('acme-chat-1')")
        ),
    );
    assert_eq!(provider(&resolved), Some("openai"));
    assert_eq!(
        resolved.model,
        ModelId::FromConstant {
            name: "C0".into(),
            value: "acme-chat-1".into()
        }
    );
    let too_deep = one(
        "src/chat.ts",
        &format!(
            "{head}{}await generateText({{ model: C8, prompt: 'x' }});\n",
            ecma_chain(8, "openai('acme-chat-1')")
        ),
    );
    assert!(
        model_reason(&too_deep).contains("more than 8 constants"),
        "{}",
        model_reason(&too_deep)
    );
}

#[test]
fn constants_that_refer_to_each_other_stop_at_the_limit() {
    let site = one(
        "src/chat.ts",
        "import { generateText } from 'ai';\nconst A = B;\nconst B = A;\nawait generateText({ model: A, prompt: 'x' });\n",
    );
    assert!(
        model_reason(&site).contains("more than 8 constants"),
        "{}",
        model_reason(&site)
    );
}

#[test]
fn a_subscript_into_a_constant_object_resolves_and_a_computed_one_does_not() {
    let head = "import OpenAI from 'openai';\nconst openai = new OpenAI();\nconst CONFIG = { fallback: 'acme-old-1', models: { draft: 'acme-draft-1', chat: 'acme-chat-1' } };\n";
    let site = one(
        "src/chat.ts",
        &format!("{head}openai.chat.completions.create({{ model: CONFIG.models['chat'], messages: [] }});\n"),
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "CONFIG.models.chat".into(),
            value: "acme-chat-1".into()
        }
    );
    let computed = one(
        "src/chat.ts",
        &format!("{head}openai.chat.completions.create({{ model: CONFIG.models[kind], messages: [] }});\n"),
    );
    assert!(model_reason(&computed).contains("computed at runtime"));
}

#[test]
fn a_property_counts_toward_the_constant_limit() {
    let call = "import OpenAI from 'openai';\nconst openai = new OpenAI();\n";
    let resolved = one(
        "src/chat.ts",
        &format!(
            "{call}{}const CONFIG = {{ chat: C6 }};\nopenai.chat.completions.create({{ model: CONFIG.chat, messages: [] }});\n",
            ecma_chain(6, "'acme-chat-1'")
        ),
    );
    assert_eq!(
        resolved.model,
        ModelId::FromConstant {
            name: "C0".into(),
            value: "acme-chat-1".into()
        }
    );
    let too_deep = one(
        "src/chat.ts",
        &format!(
            "{call}{}const CONFIG = {{ chat: C7 }};\nopenai.chat.completions.create({{ model: CONFIG.chat, messages: [] }});\n",
            ecma_chain(7, "'acme-chat-1'")
        ),
    );
    assert!(
        model_reason(&too_deep).contains("more than 8 constants"),
        "{}",
        model_reason(&too_deep)
    );
}

#[test]
fn a_destructured_parameter_is_a_parameter_and_a_default_value_is_not() {
    let head = "import OpenAI from 'openai';\nconst openai = new OpenAI();\nconst MODEL = 'acme-chat-1';\n";
    let destructured = one(
        "src/chat.ts",
        &format!("{head}export function reply({{ model }}) {{\n  return openai.chat.completions.create({{ model, messages: [] }});\n}}\n"),
    );
    assert!(
        model_reason(&destructured).contains("parameter `model`"),
        "{}",
        model_reason(&destructured)
    );
    let defaulted = one(
        "src/chat.ts",
        &format!("{head}export function reply(tone = MODEL) {{\n  return openai.chat.completions.create({{ model: MODEL, messages: [tone] }});\n}}\n"),
    );
    assert_eq!(
        defaulted.model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-chat-1".into()
        }
    );
}

#[test]
fn other_locals_and_a_method_of_the_same_name_do_not_shadow_a_constant() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nconst MODEL = 'acme-chat-1';\nexport function reply() {\n  const messages = [];\n  const helpers = { MODEL() { return 1; } };\n  return openai.chat.completions.create({ model: MODEL, messages, helpers });\n}\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-chat-1".into()
        }
    );
}

#[test]
fn an_object_of_handlers_bound_to_a_name_adds_that_name_to_the_scope() {
    use crate::ai_app::inventory::Scope;
    let found = sites(&[(
        "src/handlers.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nexport const handlers = {\n  chat: () => openai.chat.completions.create({ model: 'acme-chat-1', messages: [] }),\n};\nexport default {\n  draft() {\n    return openai.chat.completions.create({ model: 'acme-draft-1', messages: [] });\n  },\n};\nexport const warmup = { first: openai.embeddings.create({ model: 'acme-embed-1', input: 'x' }) };\n",
    )]);
    let scopes: Vec<Scope> = found.iter().map(|s| s.location().scope.clone()).collect();
    assert_eq!(
        scopes,
        vec![
            Scope::function(["handlers", "chat"]),
            Scope::function(["draft"]),
            Scope::Module,
        ],
        "{found:#?}"
    );
}

#[test]
fn functions_assigned_or_stored_in_fields_are_named_by_their_target() {
    use crate::ai_app::inventory::Scope;
    let found = sites(&[(
        "src/handlers.js",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nmodule.exports.chat = function () {\n  return openai.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n};\nlet draft;\ndraft = function () {\n  return openai.chat.completions.create({ model: 'acme-draft-1', messages: [] });\n};\nclass Assistant {\n  reply = async () => openai.chat.completions.create({ model: 'acme-reply-1', messages: [] });\n}\n",
    )]);
    let scopes: Vec<Scope> = found.iter().map(|s| s.location().scope.clone()).collect();
    assert_eq!(
        scopes,
        vec![
            Scope::function(["chat"]),
            Scope::function(["draft"]),
            Scope::function(["Assistant", "reply"]),
        ],
        "{found:#?}"
    );
}

// ── Python ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_python_client_class_imported_under_another_name_is_still_the_client() {
    let site = one(
        "app/chat.py",
        "from openai import OpenAI as Client\n\nclient = Client()\nclient.chat.completions.create(model=\"acme-chat-1\", messages=[])\n",
    );
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
}

#[test]
fn a_python_client_of_another_imported_library_hides_a_model_shaped_call() {
    none(
        "app/notify.py",
        "from acme_courier import Courier\n\ncourier = Courier()\ncourier.messages.create(model=\"acme-template-1\", to=\"x\")\n",
    );
}

#[test]
fn a_python_client_on_self_serves_the_other_methods() {
    let site = one(
        "app/assistant.py",
        "from anthropic import Anthropic\n\n\nclass Assistant:\n    def __init__(self):\n        self.client = Anthropic()\n\n    def reply(self):\n        return self.client.messages.create(model=\"acme-sonnet-1\", max_tokens=5, messages=[])\n",
    );
    assert_eq!(site.library, "anthropic");
    assert_eq!(provider(&site), Some("anthropic"));
}

#[test]
fn a_python_method_on_an_sdk_module_that_is_no_client_is_not_a_call() {
    none(
        "app/chat.py",
        "import mistralai\nfrom mistralai import models as mm\n\nmistralai.chat.complete(model=\"acme-small-1\", messages=[])\nmm.chat.complete(model=\"acme-small-1\", messages=[])\n",
    );
}

#[test]
fn a_python_class_attribute_resolves_with_its_path() {
    let site = one(
        "app/chat.py",
        "from openai import OpenAI\n\n\nclass Settings:\n    CHAT_MODEL = \"acme-chat-1\"\n\n\nclient = OpenAI()\nclient.chat.completions.create(model=Settings.CHAT_MODEL, messages=[])\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "Settings.CHAT_MODEL".into(),
            value: "acme-chat-1".into()
        }
    );
}

#[test]
fn init_chat_model_reads_only_a_plain_provider_prefix() {
    let found = sites(&[(
        "app/models.py",
        "from langchain.chat_models import init_chat_model\na = init_chat_model(\"google_genai:acme-flash-1\")\nb = init_chat_model(\"acme-host:acme-chat-1\")\nc = init_chat_model(\":acme-chat-1\")\nd = init_chat_model(\"acme/hub:acme-chat-1\")\ne = init_chat_model(\"acme-chat-1\", model_provider=\"Anthropic\")\n",
    )]);
    let providers: Vec<Option<&str>> = found.iter().map(provider).collect();
    assert_eq!(
        providers,
        vec![
            Some("google_genai"),
            Some("acme-host"),
            None,
            None,
            Some("anthropic"),
        ],
        "{found:#?}"
    );
}

/// `n + 1` module-level names in a chain, `C0` holding `value`, as Python source lines.
fn python_chain(n: usize, value: &str) -> String {
    let mut out = format!("C0 = {value}\n");
    for i in 1..=n {
        out.push_str(&format!("C{i} = C{}\n", i - 1));
    }
    out
}

#[test]
fn a_python_chain_of_eight_names_resolves_and_nine_do_not() {
    let head = "from openai import OpenAI\n\nclient = OpenAI()\n";
    let model = |n: usize, arg: &str| {
        one(
            "app/chat.py",
            &format!(
                "{head}{}client.chat.completions.create(model={arg}, messages=[])\n",
                python_chain(n, "\"acme-chat-1\"")
            ),
        )
        .model
    };
    let resolved = ModelId::FromConstant {
        name: "C0".into(),
        value: "acme-chat-1".into(),
    };
    assert_eq!(model(7, "C7"), resolved);
    assert!(matches!(model(8, "C8"), ModelId::NotDetermined { .. }));
    let env = ModelId::EnvironmentDefault {
        variable: "ACME_MODEL".into(),
        default: "acme-chat-1".into(),
    };
    // An environment default counts its constants toward the same limit, both as a `getenv`
    // default and after `or`.
    assert_eq!(model(6, "os.getenv(\"ACME_MODEL\", C6)"), env);
    assert_eq!(model(6, "os.getenv(\"ACME_MODEL\") or C6"), env);
    for deep in [
        "os.getenv(\"ACME_MODEL\", C7)",
        "os.getenv(\"ACME_MODEL\") or C7",
    ] {
        let site = model(7, deep);
        assert!(
            matches!(&site, ModelId::NotDetermined { reason } if reason.as_str().contains("ACME_MODEL")),
            "{deep}: {site:?}"
        );
    }
}

#[test]
fn a_python_dict_entry_resolves_by_its_key_and_a_parameter_shadows_the_dict() {
    let head = "from openai import OpenAI\n\nclient = OpenAI()\nSETTINGS = {\"draft_model\": \"acme-draft-1\", \"chat_model\": \"acme-chat-1\"}\n";
    let site = one(
        "app/chat.py",
        &format!(
            "{head}client.chat.completions.create(model=SETTINGS[\"chat_model\"], messages=[])\n"
        ),
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "SETTINGS[\"chat_model\"]".into(),
            value: "acme-chat-1".into()
        }
    );
    let shadowed = one(
        "app/chat.py",
        &format!("{head}\n\ndef reply(SETTINGS):\n    return client.chat.completions.create(model=SETTINGS[\"chat_model\"], messages=[])\n"),
    );
    assert!(
        model_reason(&shadowed).contains("parameter `SETTINGS`"),
        "{}",
        model_reason(&shadowed)
    );
}

#[test]
fn a_python_dict_entry_counts_toward_the_constant_limit() {
    let head = "from openai import OpenAI\n\nclient = OpenAI()\n";
    let model = |n: usize| {
        one(
            "app/chat.py",
            &format!(
                "{head}{}SETTINGS = {{\"chat_model\": C{n}}}\nclient.chat.completions.create(model=SETTINGS[\"chat_model\"], messages=[])\n",
                python_chain(n, "\"acme-chat-1\"")
            ),
        )
        .model
    };
    assert_eq!(
        model(6),
        ModelId::FromConstant {
            name: "C0".into(),
            value: "acme-chat-1".into()
        }
    );
    assert!(matches!(model(7), ModelId::NotDetermined { .. }));
}

#[test]
fn every_python_parameter_form_is_a_parameter() {
    let found = sites(&[(
        "app/chat.py",
        "from openai import OpenAI\n\nclient = OpenAI()\nmodel = \"acme-chat-1\"\n\n\ndef plain(model):\n    return client.chat.completions.create(model=model, messages=[])\n\n\ndef defaulted(model=\"acme-chat-2\"):\n    return client.chat.completions.create(model=model, messages=[])\n\n\ndef typed(model: str):\n    return client.chat.completions.create(model=model, messages=[])\n\n\ndef typed_defaulted(model: str = \"acme-chat-2\"):\n    return client.chat.completions.create(model=model, messages=[])\n\n\ndef splat(*model):\n    return client.chat.completions.create(model=model, messages=[])\n\n\ndef keywords(**model):\n    return client.chat.completions.create(model=model, messages=[])\n",
    )]);
    assert_eq!(found.len(), 6, "{found:#?}");
    for site in &found {
        assert!(
            model_reason(site).contains("parameter `model`"),
            "{:?}: {}",
            site.location().scope,
            model_reason(site)
        );
    }
}

#[test]
fn a_python_name_assigned_in_the_function_shadows_the_module_one() {
    let head = "from openai import OpenAI\n\nclient = OpenAI()\nMODEL = \"acme-chat-1\"\nSETTINGS = {\"chat_model\": \"acme-chat-1\"}\n";
    let found = sites(&[(
        "app/chat.py",
        &format!("{head}\n\ndef reply(kind):\n    MODEL = kind\n    SETTINGS = {{\"chat_model\": kind}}\n    client.chat.completions.create(model=MODEL, messages=[])\n    return client.chat.completions.create(model=SETTINGS[\"chat_model\"], messages=[])\n"),
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(model_reason(&found[0]).contains("inside the function"));
    assert!(model_reason(&found[1]).contains("inside the function"));
}

#[test]
fn a_python_environ_subscript_names_its_variable() {
    let site = one(
        "app/chat.py",
        "import os\nfrom openai import OpenAI\n\nclient = OpenAI()\nclient.chat.completions.create(model=os.environ[\"ACME_CHAT_MODEL\"], messages=[])\n",
    );
    assert!(
        model_reason(&site).contains("environment variable `ACME_CHAT_MODEL`"),
        "{}",
        model_reason(&site)
    );
}

#[test]
fn python_lambdas_take_the_name_or_the_call_they_are_given_to() {
    use crate::ai_app::inventory::Scope;
    let found = sites(&[(
        "app/routes.py",
        "from openai import OpenAI\n\nclient = OpenAI()\nreply = lambda: client.chat.completions.create(model=\"acme-chat-1\", messages=[])\napp.add_route(\"/chat\", lambda: client.chat.completions.create(model=\"acme-chat-2\", messages=[]))\napp.register(\"/draft\", handler=lambda: client.chat.completions.create(model=\"acme-chat-3\", messages=[]))\n",
    )]);
    let scopes: Vec<Scope> = found.iter().map(|s| s.location().scope.clone()).collect();
    assert_eq!(
        scopes,
        vec![
            Scope::function(["reply"]),
            Scope::function([Scope::callback_segment("app.add_route", Some("/chat"))]),
            Scope::function([Scope::callback_segment("app.register", Some("/draft"))]),
        ],
        "{found:#?}"
    );
}

#[test]
fn the_length_and_key_shape_limits_sit_exactly_where_documented() {
    let at_limit = "a".repeat(MAX_MODEL_ID_CHARS);
    let key_length = "a1".repeat(16);
    let found = sites(&[(
        "src/chat.ts",
        &format!("import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({{ model: '{at_limit}' }});\nc.chat.completions.create({{ model: 'acme4' }});\nc.chat.completions.create({{ model: '{key_length}' }});\n"),
    )]);
    assert_eq!(found[0].model, literal(&at_limit));
    assert_eq!(found[1].model, literal("acme4"));
    assert!(
        model_reason(&found[2]).contains("key or token"),
        "{}",
        model_reason(&found[2])
    );
}

#[test]
fn a_name_defined_nowhere_in_the_file_says_so() {
    let site = one(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nopenai.chat.completions.create({ model: CHAT_MODEL, messages: [] });\n",
    );
    assert!(
        model_reason(&site).contains("`CHAT_MODEL`, which is not defined in this file"),
        "{}",
        model_reason(&site)
    );
}

#[test]
fn a_require_of_a_named_export_binds_the_client_class() {
    let site = one(
        "src/chat.js",
        "const OpenAI = require('openai').OpenAI;\nconst client = new OpenAI();\nclient.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
    );
    assert_eq!(provider(&site), Some("openai"));
}

#[test]
fn an_options_object_without_a_model_names_none_and_a_spread_hides_it() {
    let found = sites(&[(
        "src/chat.ts",
        "import OpenAI from 'openai';\nconst openai = new OpenAI();\nopenai.chat.completions.create({ messages: [] });\nopenai.chat.completions.create({ ...base, messages: [] });\n",
    )]);
    assert!(
        model_reason(&found[0]).contains("names no model"),
        "{found:#?}"
    );
    assert!(
        model_reason(&found[1]).contains("built outside"),
        "{found:#?}"
    );
}

#[test]
fn a_python_import_names_the_module_it_comes_from() {
    let found = sites(&[(
        "app/chat.py",
        "from openai import OpenAI\nfrom acme_config.models import CHAT_MODEL\nimport DRAFT_MODEL\n\nclient = OpenAI()\nclient.chat.completions.create(model=CHAT_MODEL, messages=[])\nclient.chat.completions.create(model=DRAFT_MODEL, messages=[])\n",
    )]);
    assert!(
        model_reason(&found[0]).contains("imported from `acme_config.models`;"),
        "{}",
        model_reason(&found[0])
    );
    assert!(
        model_reason(&found[1]).contains("imported from `DRAFT_MODEL`;"),
        "{}",
        model_reason(&found[1])
    );
}

#[test]
fn other_python_locals_and_conditions_do_not_shadow_a_constant() {
    let site = one(
        "app/chat.py",
        "from openai import OpenAI\n\nclient = OpenAI()\nMODEL = \"acme-chat-1\"\n\n\ndef reply(fallback):\n    messages = []\n    if MODEL or fallback:\n        return client.chat.completions.create(model=MODEL, messages=messages)\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-chat-1".into()
        }
    );
}

/// The ledgered `shared_operation` survivor is equivalent only while this holds: every method path
/// of two segments or more (the paths the shape rule matches) has one operation across the
/// table, and a known one.
#[test]
fn every_method_path_the_shape_rule_can_match_has_one_known_operation() {
    use super::super::table::{sdks_for, SdkLang};
    use std::collections::HashMap;
    for lang in [SdkLang::Ecma, SdkLang::Python] {
        let mut seen: HashMap<&str, Option<Operation>> = HashMap::new();
        for sdk in sdks_for(lang) {
            for shape in sdk.methods.iter().filter(|s| s.name.contains('.')) {
                assert!(shape.operation.is_some(), "{}", shape.name);
                let first = *seen.entry(shape.name).or_insert(shape.operation);
                assert_eq!(first, shape.operation, "{}", shape.name);
            }
        }
    }
}
