//! Round 2 review of PR 823 (round 3 fixes): scope of a reassigned client (B), duplicate keys and
//! spreads in constant objects (C), the other Anthropic cloud clients and the class of unlisted
//! classes from a listed SDK (D), the shared-variable reason (F) and the two nits (class-body and
//! wildcard-import writes). Each test failed on the round 2 code.

use super::*;

// ── B: a reassigned client takes the scope where its name is declared ───────────────────────

#[test]
fn b_javascript_a_declared_client_reassigned_to_another_sdk_keeps_the_call() {
    let site = one(
        "src/reply.ts",
        r#"import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";

export function reply(kind) {
  let client = new OpenAI();
  if (kind === "anthropic") client = new Anthropic();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}
"#,
    );
    assert_eq!(site.library, "@anthropic-ai/sdk");
    assert_eq!(site.model, literal("acme-sonnet-1"));
    let reason = site.provider.reason().expect("provider not determined");
    assert!(reason.as_str().contains("more than one SDK"), "{reason}");
}

#[test]
fn b_javascript_twin_a_client_of_the_same_name_in_another_function_stays_separate() {
    let found = sites(&[(
        "src/reply.ts",
        r#"import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";

export function a(kind) {
  let client = new OpenAI();
  if (kind) client = new Anthropic();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}

export function b() {
  const client = new OpenAI();
  return client.chat.completions.create({ model: "acme-chat-1", messages: [] });
}
"#,
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let chat = found
        .iter()
        .find(|s| s.model == literal("acme-chat-1"))
        .unwrap();
    assert_eq!(provider(chat), Some("openai"));
    let messages = found
        .iter()
        .find(|s| s.model == literal("acme-sonnet-1"))
        .unwrap();
    assert!(messages.provider.reason().is_some());
}

#[test]
fn b_javascript_an_assignment_to_a_module_variable_from_a_function_stays_module_wide() {
    let site = one(
        "src/reply.ts",
        r#"import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";

let client = new OpenAI();
export function switchProvider() {
  client = new Anthropic();
}
export function reply() {
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}
"#,
    );
    assert_eq!(site.model, literal("acme-sonnet-1"));
}

#[test]
fn b_python_a_client_reassigned_through_global_is_visible_everywhere() {
    let site = one(
        "app/switch.py",
        r#"from openai import OpenAI
from anthropic import Anthropic

client = OpenAI()


def switch():
    global client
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
fn b_python_twin_a_local_of_the_same_name_in_a_function_stays_in_the_function() {
    let found = sites(&[(
        "app/switch.py",
        r#"from openai import OpenAI
from anthropic import Anthropic

client = OpenAI()


def local():
    client = Anthropic()
    return client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])


client.chat.completions.create(model="acme-chat-1", messages=[])
"#,
    )]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let chat = found
        .iter()
        .find(|s| s.model == literal("acme-chat-1"))
        .unwrap();
    assert_eq!(provider(chat), Some("openai"));
    assert_eq!(chat.library, "openai");
}

// ── C: the last key wins and a spread after it can replace it ───────────────────────────────

#[test]
fn c_javascript_a_spread_after_the_key_in_a_constant_object_is_not_settled() {
    let site = one(
        "src/a.ts",
        r#"import OpenAI from "openai";
const CONFIG = { model: "acme-1", ...overrides };
new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
"#,
    );
    let reason = model_reason(&site);
    assert!(reason.contains("spreads"), "{reason}");
}

#[test]
fn c_javascript_the_last_duplicate_key_wins() {
    let site = one(
        "src/a.ts",
        r#"import OpenAI from "openai";
const CONFIG = { model: "acme-a", model: "acme-b" };
new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
"#,
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "CONFIG.model".into(),
            value: "acme-b".into()
        }
    );
}

#[test]
fn c_javascript_twin_a_spread_before_the_key_does_not_replace_it() {
    let site = one(
        "src/a.ts",
        r#"import OpenAI from "openai";
const CONFIG = { ...defaults, model: "acme-1" };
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
fn c_python_a_double_star_after_the_key_in_a_constant_dict_is_not_settled() {
    let site = one(
        "app/a.py",
        r#"from openai import OpenAI

SETTINGS = {"chat_model": "acme-1", **overrides}
OpenAI().chat.completions.create(model=SETTINGS["chat_model"], messages=[])
"#,
    );
    let reason = model_reason(&site);
    assert!(reason.contains("spreads"), "{reason}");
}

#[test]
fn c_python_the_last_duplicate_key_wins() {
    let site = one(
        "app/a.py",
        r#"from openai import OpenAI

SETTINGS = {"chat_model": "acme-a", "chat_model": "acme-b"}
OpenAI().chat.completions.create(model=SETTINGS["chat_model"], messages=[])
"#,
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "SETTINGS[\"chat_model\"]".into(),
            value: "acme-b".into()
        }
    );
}

#[test]
fn c_python_twin_a_double_star_before_the_key_does_not_replace_it() {
    let site = one(
        "app/a.py",
        r#"from openai import OpenAI

SETTINGS = {**defaults, "chat_model": "acme-1"}
OpenAI().chat.completions.create(model=SETTINGS["chat_model"], messages=[])
"#,
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "SETTINGS[\"chat_model\"]".into(),
            value: "acme-1".into()
        }
    );
}

// ── D: the other Anthropic cloud clients, and unlisted classes of a listed SDK ──────────────

#[test]
fn d_javascript_the_other_anthropic_cloud_clients_are_call_sites_with_the_provider_open() {
    for (module, class) in [
        ("@anthropic-ai/bedrock-sdk", "AnthropicBedrockMantle"),
        ("@anthropic-ai/aws-sdk", "AnthropicAws"),
        ("@anthropic-ai/foundry-sdk", "AnthropicFoundry"),
        ("@anthropic-ai/google-cloud-sdk", "AnthropicGoogleCloud"),
    ] {
        let named = format!("import {{ {class} }} from '{module}';");
        let default = format!("import {class} from '{module}';");
        for (import, expect_provider_reason) in [
            (named, true),
            (default, module != "@anthropic-ai/bedrock-sdk"),
        ] {
            let source = format!(
                "{import}\nconst client = new {class}();\nclient.messages.create({{ model: 'acme-sonnet-1', max_tokens: 5, messages: [] }});\n"
            );
            let site = one("src/cloud.ts", &source);
            assert_eq!(site.model, literal("acme-sonnet-1"), "{module}");
            if expect_provider_reason {
                let reason = site.provider.reason().expect("provider not determined");
                assert!(reason.as_str().contains(class), "{module}: {reason}");
            }
        }
    }
}

#[test]
fn d_javascript_twin_the_same_classes_from_a_local_module_are_not_call_sites() {
    for class in [
        "AnthropicBedrockMantle",
        "AnthropicAws",
        "AnthropicFoundry",
        "AnthropicGoogleCloud",
    ] {
        none(
            "src/cloud.ts",
            &format!(
                "import {{ {class} }} from './local-cloud';\nconst client = new {class}();\nclient.messages.create({{ model: 'acme-sonnet-1', max_tokens: 5, messages: [] }});\n"
            ),
        );
    }
}

#[test]
fn d_javascript_an_unlisted_class_from_a_listed_vendor_scope_stays_open_to_the_shape_rule() {
    let site = one(
        "src/cloud.ts",
        "import { AnthropicNextCloud } from '@anthropic-ai/next-cloud-sdk';\nconst client = new AnthropicNextCloud();\nclient.messages.create({ model: 'acme-sonnet-1', max_tokens: 5, messages: [] });\n",
    );
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert!(site.provider.reason().is_some(), "{site:#?}");
}

#[test]
fn d_javascript_an_unlisted_class_from_a_listed_module_stays_open_to_the_shape_rule() {
    let site = one(
        "src/cloud.ts",
        "import { AnthropicNext } from '@anthropic-ai/sdk';\nconst client = new AnthropicNext();\nclient.messages.create({ model: 'acme-sonnet-1', max_tokens: 5, messages: [] });\n",
    );
    assert_eq!(site.model, literal("acme-sonnet-1"));
}

#[test]
fn d_javascript_twin_an_unlisted_class_from_an_unrelated_scope_is_not_a_call_site() {
    none(
        "src/cloud.ts",
        "import { Mailer } from '@acme/mail';\nconst client = new Mailer();\nclient.messages.create({ model: 'acme-sonnet-1', max_tokens: 5, messages: [] });\n",
    );
}

#[test]
fn d_python_an_unlisted_class_from_a_listed_module_stays_open_to_the_shape_rule() {
    let site = one(
        "app/cloud.py",
        "from anthropic import AnthropicNextCloud\nclient = AnthropicNextCloud()\nclient.messages.create(model='acme-sonnet-1', max_tokens=5, messages=[])\n",
    );
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert!(site.provider.reason().is_some(), "{site:#?}");
}

#[test]
fn d_python_twin_an_unlisted_class_from_an_unrelated_module_is_not_a_call_site() {
    none(
        "app/cloud.py",
        "from acme_mail import Mailer\nclient = Mailer()\nclient.messages.create(model='acme-sonnet-1', max_tokens=5, messages=[])\n",
    );
}

// ── F: a client and a non-client in one variable ────────────────────────────────────────────

#[test]
fn f_a_client_and_a_non_client_in_one_variable_do_not_say_more_than_one_sdk() {
    let site = one(
        "app/switch.py",
        r#"from openai import OpenAI
from acme_mail import Mailer

if use_mail:
    client = Mailer()
else:
    client = OpenAI()
client.chat.completions.create(model="acme-chat-1", messages=[])
"#,
    );
    let reason = site.provider.reason().expect("provider not determined");
    assert!(
        reason.as_str().contains("SDK client or another object"),
        "{reason}"
    );
    assert!(!reason.as_str().contains("more than one SDK"), "{reason}");
}

// ── Nits: class-body writes and wildcard imports ────────────────────────────────────────────

#[test]
fn g_a_class_attribute_written_in_a_block_or_through_cls_is_not_settled() {
    for body in [
        "class Config:\n    MODEL = 'acme-a'\n    if DEBUG:\n        MODEL = 'acme-b'\n",
        "class Config:\n    MODEL = 'acme-a'\n\n    @classmethod\n    def load(cls):\n        cls.MODEL = read()\n",
    ] {
        let source = format!(
            "from openai import OpenAI\n{body}\nOpenAI().chat.completions.create(model=Config.MODEL, messages=[])\n"
        );
        let reason = model_reason(&one("app/a.py", &source));
        assert!(!reason.is_empty(), "{body}");
    }
}

#[test]
fn g_twin_a_class_attribute_written_once_is_settled() {
    let site = one(
        "app/a.py",
        "from openai import OpenAI\nclass Config:\n    MODEL = 'acme-a'\n\n    @classmethod\n    def load(cls):\n        cls.OTHER = read()\n\nOpenAI().chat.completions.create(model=Config.MODEL, messages=[])\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "Config.MODEL".into(),
            value: "acme-a".into()
        }
    );
}

#[test]
fn h_a_wildcard_import_can_rebind_a_module_name() {
    let site = one(
        "app/a.py",
        "from openai import OpenAI\nMODEL = 'acme-a'\nfrom config import *\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n",
    );
    let reason = model_reason(&site);
    assert!(reason.contains("more than once"), "{reason}");
}

#[test]
fn h_twin_a_named_import_of_another_name_does_not_unsettle_a_constant() {
    let site = one(
        "app/a.py",
        "from openai import OpenAI\nfrom config import OTHER\nMODEL = 'acme-a'\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n",
    );
    assert_eq!(
        site.model,
        ModelId::FromConstant {
            name: "MODEL".into(),
            value: "acme-a".into()
        }
    );
}
