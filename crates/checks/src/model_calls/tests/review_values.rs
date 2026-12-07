//! Round 1 review of PR 823, values: Python module names written outside top-level statements
//! (finding 3), option objects and constants the code overrides (finding 4), the
//! `init_chat_model` provider (finding 7) and Vercel provider packages outside the table
//! (finding 11). Each test failed on the round 1 code.

use super::*;

/// The not-determined reason of the one call in a Python file that calls `model=MODEL`.
#[track_caller]
fn python_reason(module_body: &str) -> String {
    let source = format!(
        "from openai import OpenAI\n{module_body}\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n"
    );
    model_reason(&one("app/a.py", &source))
}

// ── Finding 3: every module-level write counts ──────────────────────────────────────────────

#[test]
fn f3_a_write_inside_a_module_level_block_makes_the_name_reassigned() {
    for body in [
        "MODEL = 'acme-a'\nif settings.DEBUG:\n    MODEL = 'acme-b'\n",
        "MODEL = 'acme-a'\ntry:\n    MODEL = load()\nexcept Exception:\n    pass\n",
        "MODEL = 'acme-a'\nwith open('m') as f:\n    MODEL = f.read()\n",
        "MODEL = 'acme-a'\nfor MODEL in ['acme-b']:\n    pass\n",
        "MODEL = 'acme-a'\nwith open('m') as MODEL:\n    pass\n",
        "MODEL = 'acme-a'\nwhile not ready:\n    MODEL = 'acme-b'\n",
        "MODEL = 'acme-a'\ntry:\n    pass\nexcept Exception as MODEL:\n    pass\n",
        "MODEL = 'acme-a'\nif (MODEL := load()):\n    pass\n",
        "MODEL = 'acme-a'\n\n\ndef MODEL():\n    pass\n",
        "MODEL = 'acme-a'\n\n\nclass MODEL:\n    pass\n",
        "MODEL = 'acme-a'\nMODEL += '-b'\n",
    ] {
        let reason = python_reason(body);
        assert!(reason.contains("more than once"), "{body}: {reason}");
    }
}

#[test]
fn f3_a_global_write_in_a_function_makes_the_name_reassigned() {
    let reason = python_reason(
        "MODEL = 'acme-a'\n\n\ndef configure(name):\n    global MODEL\n    MODEL = name\n",
    );
    assert!(reason.contains("more than once"), "{reason}");
}

#[test]
fn f3_a_tuple_target_is_a_write() {
    let reason = python_reason("MODEL = 'acme-a'\nMODEL, OTHER = 'acme-b', 1\n");
    assert!(reason.contains("more than once"), "{reason}");
    let reason = python_reason("MODEL, OTHER = 'acme-b', 1\n");
    assert!(reason.contains("not settle"), "{reason}");
}

#[test]
fn f3_an_import_and_an_assignment_of_one_name_are_two_writes() {
    let reason = python_reason("from .settings import MODEL\nMODEL = 'acme-a'\n");
    assert!(reason.contains("more than once"), "{reason}");
}

#[test]
fn f3_twin_a_local_of_the_same_name_in_another_function_is_not_a_module_write() {
    let site = one(
        "app/a.py",
        "from openai import OpenAI\nMODEL = 'acme-a'\nif settings.DEBUG:\n    pass\n\n\ndef other():\n    MODEL = 'acme-b'\n    return MODEL\n\n\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-a".into()
        }
    );
}

// ── Finding 4: values the code overrides ────────────────────────────────────────────────────

#[test]
fn f4_a_spread_after_the_model_key_can_replace_it() {
    let found = sites(&[(
        "src/a.ts",
        r#"import OpenAI from "openai";
const DEFAULT_MODEL = "acme-1";
const c = new OpenAI();
c.chat.completions.create({ model: DEFAULT_MODEL, ...overrides });
c.chat.completions.create({ ...defaults, model: "acme-2", messages: [] });
"#,
    )]);
    assert_eq!(found.len(), 2);
    assert!(
        model_reason(&found[0]).contains("built outside"),
        "{found:#?}"
    );
    assert_eq!(found[1].model, literal("acme-2"));
}

#[test]
fn f4_javascript_a_constant_object_the_file_mutates_is_not_settled() {
    let found = sites(&[(
        "src/a.ts",
        r#"import OpenAI from "openai";
const CONFIG = { model: "acme-1", models: { chat: "acme-2" } };
const REQUEST = { model: "acme-3", messages: [] };
CONFIG.model = process.env.ACME_MODEL;
CONFIG["models"] = loadModels();
Object.assign(REQUEST, overrides);
const c = new OpenAI();
c.chat.completions.create({ model: CONFIG.model, messages: [] });
c.chat.completions.create({ model: CONFIG.models.chat, messages: [] });
c.chat.completions.create(REQUEST);
const OTHER = { model: "acme-4", models: { n: 1 } };
delete OTHER.model;
OTHER.models.n++;
c.chat.completions.create({ model: OTHER.model, messages: [] });
const COUNTED = { model: "acme-5" };
COUNTED.model++;
c.chat.completions.create({ model: COUNTED.model, messages: [] });
"#,
    )]);
    assert_eq!(found.len(), 5);
    for site in &found {
        assert!(model_reason(site).contains("more than once"), "{site:#?}");
    }
}

#[test]
fn f4_javascript_twin_a_write_to_another_key_leaves_the_constant_settled() {
    let site = one(
        "src/a.ts",
        r#"import OpenAI from "openai";
const CONFIG = { model: "acme-1", retries: 1 };
CONFIG.retries = 3;
CONFIG["retries"] = 4;
log(typeof CONFIG.model, !CONFIG.model);
function local(CONFIG) {
  CONFIG.model = "acme-other";
}
new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
"#,
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "CONFIG.model".into(),
            value: "acme-1".into()
        }
    );
}

#[test]
fn f4_python_a_constant_dict_or_class_the_file_mutates_is_not_settled() {
    let found = sites(&[(
        "app/a.py",
        r#"from openai import OpenAI

SETTINGS = {"chat_model": "acme-1"}


class Config:
    MODEL = "acme-2"


SETTINGS["chat_model"] = os.environ["ACME_MODEL"]


def configure():
    Config.MODEL = load()


c = OpenAI()
c.chat.completions.create(model=SETTINGS["chat_model"], messages=[])
c.chat.completions.create(model=Config.MODEL, messages=[])
"#,
    )]);
    assert_eq!(found.len(), 2);
    for site in &found {
        assert!(model_reason(site).contains("more than once"), "{site:#?}");
    }
}

#[test]
fn f4_python_twin_a_write_to_another_key_leaves_the_constant_settled() {
    let site = one(
        "app/a.py",
        "from openai import OpenAI\nSETTINGS = {'chat_model': 'acme-1', 'retries': 1}\nSETTINGS['retries'] = 3\nOpenAI().chat.completions.create(model=SETTINGS['chat_model'], messages=[])\n",
    );
    assert_eq!(site.model.value(), Some("acme-1"));
}

#[test]
fn f4_a_parameter_that_shadows_a_module_request_is_not_the_module_one() {
    let found = sites(&[(
        "src/a.ts",
        r#"import OpenAI from "openai";
const request = { model: "acme-1", messages: [] };
const c = new OpenAI();
export function send(request) {
  return c.chat.completions.create(request);
}
c.chat.completions.create(request);
"#,
    )]);
    assert_eq!(found.len(), 2);
    assert!(
        model_reason(&found[0]).contains("built outside"),
        "{found:#?}"
    );
    assert_eq!(
        found[1].model,
        ModelId::FromConstant {
            name: "request.model".into(),
            value: "acme-1".into()
        }
    );
}

// ── Finding 7: init_chat_model takes only LangChain's provider keys ─────────────────────────

#[test]
fn f7_init_chat_model_maps_langchain_provider_keys_to_the_table_names() {
    let found = sites(&[(
        "app/a.py",
        r#"from langchain.chat_models import init_chat_model
a = init_chat_model("acme-flash-1", model_provider="google_genai")
b = init_chat_model("acme-large-1", model_provider="mistralai")
c = init_chat_model("acme-flash-1", model_provider="Google-GenAI")
d = init_chat_model("google_genai:acme-flash-1")
e = init_chat_model("mistralai:acme-large-1")
f = init_chat_model("openai:acme-chat-1")
"#,
    )]);
    let got: Vec<Option<&str>> = found.iter().map(provider).collect();
    assert_eq!(
        got,
        vec![
            Some("google"),
            Some("mistral"),
            Some("google"),
            Some("google"),
            Some("mistral"),
            Some("openai"),
        ]
    );
}

#[test]
fn f7_a_prefix_outside_langchain_provider_list_is_not_a_provider() {
    let found = sites(&[(
        "app/a.py",
        r#"from langchain.chat_models import init_chat_model
a = init_chat_model("ft:acme-chat-1:acme::x")
b = init_chat_model("llama3:8b")
c = init_chat_model("acme-x", model_provider="acme")
"#,
    )]);
    assert_eq!(found.len(), 3);
    for site in &found {
        assert_eq!(provider(site), None, "{site:#?}");
    }
    assert_eq!(found[0].model, literal("ft:acme-chat-1:acme::x"));
}

#[test]
fn f7_a_langchain_provider_key_outside_the_table_is_named_but_not_mapped() {
    let site = one(
        "app/a.py",
        "from langchain.chat_models import init_chat_model\nllm = init_chat_model('acme-8b', model_provider='groq')\n",
    );
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("`groq`"), "{reason}");
}

// ── Finding 11: Vercel provider packages outside the table ──────────────────────────────────

#[test]
fn f11_a_provider_package_outside_the_table_is_named_in_the_reason() {
    let found = sites(&[(
        "src/a.ts",
        r#"import { generateText } from "ai";
import { azure } from "@ai-sdk/azure";
import { createAmazonBedrock } from "@ai-sdk/amazon-bedrock";
const bedrock = createAmazonBedrock({ region: "acme-1" });
generateText({ model: azure("acme-deployment"), prompt: "hi" });
generateText({ model: bedrock("acme-model"), prompt: "hi" });
"#,
    )]);
    assert_eq!(found.len(), 2);
    for (site, package) in found
        .iter()
        .zip(["@ai-sdk/azure", "@ai-sdk/amazon-bedrock"])
    {
        let model = model_reason(site);
        assert!(model.contains(package), "{model}");
        assert!(model.contains("outside"), "{model}");
        let provider = site.provider.reason().expect("provider not determined");
        assert!(provider.as_str().contains(package), "{provider}");
    }
}

#[test]
fn f11_a_model_maker_from_another_file_says_so() {
    let site = one(
        "src/a.ts",
        "import { generateText } from 'ai';\nimport { pick } from './models';\ngenerateText({ model: pick('acme-chat-1'), prompt: 'hi' });\n",
    );
    let reason = model_reason(&site);
    assert!(reason.contains("`./models`, another file"), "{reason}");
}

// ── Nit 16: more local declarations shadow a module constant ────────────────────────────────

#[test]
fn n16_a_loop_variable_a_catch_parameter_or_an_inner_function_shadows_a_module_constant() {
    let found = sites(&[(
        "src/a.ts",
        r#"import OpenAI from "openai";
const MODEL = "acme-1";
const c = new OpenAI();
function a(models) {
  for (const MODEL of models) c.chat.completions.create({ model: MODEL, messages: [] });
}
function b() {
  try { load(); } catch (MODEL) { c.chat.completions.create({ model: MODEL, messages: [] }); }
}
function d() {
  function MODEL() {}
  return c.chat.completions.create({ model: MODEL, messages: [] });
}
function e(models) {
  for (MODEL_NAME of models) c.chat.completions.create({ model: MODEL, messages: [] });
}
"#,
    )]);
    assert_eq!(found.len(), 4);
    for site in &found[..3] {
        assert!(
            model_reason(site).contains("inside the function"),
            "{site:#?}"
        );
    }
    assert_eq!(
        found[3].model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-1".into()
        }
    );
}

#[test]
fn f7_an_unknown_provider_key_is_not_copied_into_the_reason() {
    let site = one(
        "app/a.py",
        "from langchain.chat_models import init_chat_model\nllm = init_chat_model('acme-x', model_provider='acme-private-key')\n",
    );
    let reason = site.provider.reason().expect("provider not determined");
    assert!(!reason.as_str().contains("acme-private-key"), "{reason}");
    assert!(
        reason.as_str().contains("not in LangChain's provider list"),
        "{reason}"
    );
}

#[test]
fn f4_twin_a_write_into_another_objects_key_leaves_the_constant_settled() {
    let found = sites(&[
        (
            "src/a.ts",
            "import OpenAI from 'openai';\nconst A = { model: 'acme-1' };\nconst B = { model: 'acme-2' };\nB.model = load();\nnew OpenAI().chat.completions.create({ model: A.model, messages: [] });\n",
        ),
        (
            "app/a.py",
            "from openai import OpenAI\nA = {'model': 'acme-1'}\nB = {'model': 'acme-2'}\nB['model'] = load()\nOpenAI().chat.completions.create(model=A['model'], messages=[])\n",
        ),
    ]);
    assert_eq!(found.len(), 2);
    for site in &found {
        assert_eq!(site.model.value(), Some("acme-1"), "{site:#?}");
    }
}

#[test]
fn n16_twin_a_loop_with_no_declaration_writes_the_module_name_and_declares_nothing() {
    let site = one(
        "src/a.ts",
        "import OpenAI from 'openai';\nlet MODEL = 'acme-1';\nconst c = new OpenAI();\nfunction e(models) {\n  for (MODEL of models) {}\n  return c.chat.completions.create({ model: MODEL, messages: [] });\n}\n",
    );
    let reason = model_reason(&site);
    assert!(reason.contains("not a constant"), "{reason}");
}
