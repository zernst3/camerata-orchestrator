//! The six acceptance criteria of #458, one test (or one pair) each, and the two-SDK case.

use super::*;

/// AC1: a call with a literal model id gives one entry with that id.
#[test]
fn ac1_a_literal_model_id_gives_one_entry_with_that_id() {
    for (path, source) in [
        (
            "src/a.ts",
            "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n",
        ),
        (
            "app/a.py",
            "from openai import OpenAI\nc = OpenAI()\nc.chat.completions.create(model='acme-chat-1', messages=[])\n",
        ),
    ] {
        let site = one(path, source);
        assert_eq!(site.model, literal("acme-chat-1"), "{path}");
        assert_eq!(site.model.display_text(), "acme-chat-1");
    }
}

/// AC2: an id held in a same-file constant shows the resolved value and the constant name.
#[test]
fn ac2_a_same_file_constant_shows_its_value_and_name() {
    let js = one(
        "src/a.ts",
        r#"import Anthropic from "@anthropic-ai/sdk";
export const SUMMARY_MODEL = "acme-sonnet-2";
const client = new Anthropic();
export function summarize() {
  return client.messages.create({ model: SUMMARY_MODEL, max_tokens: 10, messages: [] });
}
"#,
    );
    assert_eq!(
        js.model,
        ModelId::FromConstant {
            name: "SUMMARY_MODEL".into(),
            value: "acme-sonnet-2".into()
        }
    );
    let py = one(
        "app/a.py",
        r#"import anthropic

SUMMARY_MODEL = "acme-sonnet-2"


def summarize():
    return anthropic.Anthropic().messages.create(model=SUMMARY_MODEL, max_tokens=10, messages=[])
"#,
    );
    assert_eq!(py.model, js.model);
}

/// AC2, the config object form: a property of a module-level constant object.
#[test]
fn ac2_a_property_of_a_same_file_config_object_resolves() {
    let js = one(
        "src/a.js",
        r#"import OpenAI from "openai";
const CONFIG = { models: { chat: "acme-chat-3" }, retries: 2 };
const client = new OpenAI();
client.chat.completions.create({ model: CONFIG.models.chat, messages: [] });
"#,
    );
    assert_eq!(
        js.model,
        ModelId::FromConstant {
            name: "CONFIG.models.chat".into(),
            value: "acme-chat-3".into()
        }
    );
    let py = one(
        "app/a.py",
        r#"from openai import OpenAI

SETTINGS = {"chat_model": "acme-chat-3"}
OpenAI().chat.completions.create(model=SETTINGS["chat_model"], messages=[])
"#,
    );
    assert_eq!(
        py.model,
        ModelId::FromConstant {
            name: "SETTINGS[\"chat_model\"]".into(),
            value: "acme-chat-3".into()
        }
    );
}

/// AC3: an id read from an environment variable with a default shows the default and the
/// variable name, marked as a default.
#[test]
fn ac3_an_environment_default_shows_the_default_and_the_variable() {
    let expected = ModelId::EnvironmentDefault {
        variable: "ACME_CHAT_MODEL".into(),
        default: "acme-chat-small".into(),
    };
    for (path, source) in [
        (
            "src/a.ts",
            "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: process.env.ACME_CHAT_MODEL ?? 'acme-chat-small', messages: [] });\n",
        ),
        (
            "src/b.ts",
            "import OpenAI from 'openai';\nconst MODEL = process.env['ACME_CHAT_MODEL'] || 'acme-chat-small';\nconst c = new OpenAI();\nc.chat.completions.create({ model: MODEL, messages: [] });\n",
        ),
        (
            "functions/c.ts",
            "import OpenAI from 'npm:openai@4';\nconst c = new OpenAI();\nc.chat.completions.create({ model: Deno.env.get('ACME_CHAT_MODEL') ?? 'acme-chat-small', messages: [] });\n",
        ),
        (
            "app/a.py",
            "import os\nfrom openai import OpenAI\nc = OpenAI()\nc.chat.completions.create(model=os.getenv('ACME_CHAT_MODEL', 'acme-chat-small'), messages=[])\n",
        ),
        (
            "app/b.py",
            "import os\nfrom openai import OpenAI\nMODEL = os.environ.get('ACME_CHAT_MODEL') or 'acme-chat-small'\nOpenAI().chat.completions.create(model=MODEL, messages=[])\n",
        ),
    ] {
        let site = one(path, source);
        assert_eq!(site.model, expected, "{path}");
        assert!(
            site.model.display_text().contains("default when ACME_CHAT_MODEL"),
            "{}",
            site.model.display_text()
        );
    }
}

/// AC3's other side: an environment variable with no default is not determined, and says so.
#[test]
fn ac3_an_environment_variable_without_a_default_is_not_determined() {
    let site = one(
        "src/a.ts",
        "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: process.env.ACME_CHAT_MODEL!, messages: [] });\n",
    );
    let reason = model_reason(&site);
    assert!(reason.contains("ACME_CHAT_MODEL"), "{reason}");
    assert!(reason.contains("no default"), "{reason}");
}

/// AC4: an id supplied by a function argument is not determined with that reason.
#[test]
fn ac4_a_function_argument_is_not_determined_with_that_reason() {
    let js = one(
        "src/a.ts",
        r#"import { Mistral } from "@mistralai/mistralai";
const client = new Mistral();
export async function ask(model: string, q: string) {
  return client.chat.complete({ model, messages: [] });
}
"#,
    );
    let reason = model_reason(&js);
    assert!(reason.contains("parameter `model`"), "{reason}");
    assert!(reason.contains("`ask`"), "{reason}");
    let py = one(
        "app/a.py",
        r#"from mistralai import Mistral


def ask(model_id, q):
    return Mistral().chat.complete(model=model_id, messages=[])
"#,
    );
    let reason = model_reason(&py);
    assert!(reason.contains("parameter `model_id`"), "{reason}");
}

/// AC4: an id defined in another file is not determined with that reason; the import is not
/// followed.
#[test]
fn ac4_an_id_from_another_file_is_not_determined_with_that_reason() {
    let found = sites(&[
        (
            "src/settings.ts",
            "export const CHAT_MODEL = 'acme-chat-9';\n",
        ),
        (
            "src/a.ts",
            "import OpenAI from 'openai';\nimport { CHAT_MODEL } from './settings';\nconst c = new OpenAI();\nc.chat.completions.create({ model: CHAT_MODEL, messages: [] });\n",
        ),
        (
            "app/a.py",
            "from openai import OpenAI\nfrom .settings import CHAT_MODEL\nOpenAI().chat.completions.create(model=CHAT_MODEL, messages=[])\n",
        ),
    ]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for site in &found {
        let reason = model_reason(site);
        assert!(reason.contains("imported from"), "{reason}");
        assert!(reason.contains("not followed"), "{reason}");
    }
}

/// AC5: an SDK named only in a comment, a string or a test file gives no entry.
#[test]
fn ac5_a_comment_a_string_or_a_test_file_gives_no_entry() {
    none(
        "src/notes.ts",
        r#"// import OpenAI from "openai"; new OpenAI().chat.completions.create({ model: "acme" })
/* client.messages.create({ model: "acme-sonnet-1" }) */
export const help = "call openai.chat.completions.create({ model: 'acme' }) to chat";
export const tpl = `new Anthropic().messages.create({ model: "acme" })`;
"#,
    );
    none(
        "app/notes.py",
        r#"# from openai import OpenAI
"""client.chat.completions.create(model="acme-chat-1")"""
HELP = "openai.chat.completions.create(model='acme')"
"#,
    );
    let calls = "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: 'acme-chat-1', messages: [] });\n";
    let py_calls = "from openai import OpenAI\nOpenAI().chat.completions.create(model='acme-chat-1', messages=[])\n";
    none("src/chat.test.ts", calls);
    none("src/__tests__/chat.ts", calls);
    none("tests/test_chat.py", py_calls);
    none("app/test_chat.py", py_calls);
}

/// AC6: a repository the domain is not armed on has no inventory at all, not an empty one;
/// an armed repository with no call site has an empty map.
#[test]
fn ac6_no_ai_library_means_no_inventory_not_an_empty_one() {
    let files = vec![(
        "src/a.ts".to_string(),
        "import OpenAI from 'openai';\nnew OpenAI().chat.completions.create({ model: 'acme-1' });\n"
            .to_string(),
    )];
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    assert_eq!(model_call_inventory(&repo, AiAppDomain::NotArmed), None);
    let empty: Vec<(String, String)> = vec![("src/a.ts".into(), "export const a = 1;\n".into())];
    let armed = model_call_inventory(
        &RepoView {
            spec: "acme/acme-shop",
            files: &empty,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        },
        AiAppDomain::Armed,
    )
    .expect("armed");
    assert!(armed.map.call_sites().is_empty());
}

/// Two SDKs in one file give two entries, each with its own provider.
#[test]
fn two_sdks_in_one_file_give_two_entries_with_the_right_provider() {
    for (path, source) in [
        (
            "src/both.ts",
            r#"import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";
const openai = new OpenAI();
const anthropic = new Anthropic();
export async function compare(q: string) {
  const a = await openai.chat.completions.create({ model: "acme-chat-1", messages: [] });
  const b = await anthropic.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
  return [a, b];
}
"#,
        ),
        (
            "app/both.py",
            r#"from openai import OpenAI
from anthropic import Anthropic

openai_client = OpenAI()
anthropic_client = Anthropic()


def compare(q):
    a = openai_client.chat.completions.create(model="acme-chat-1", messages=[])
    b = anthropic_client.messages.create(model="acme-sonnet-1", max_tokens=5, messages=[])
    return [a, b]
"#,
        ),
    ] {
        let found = sites(&[(path, source)]);
        let got: Vec<(Option<&str>, ModelId)> = found
            .iter()
            .map(|s| (provider(s), s.model.clone()))
            .collect();
        assert_eq!(
            got,
            vec![
                (Some("openai"), literal("acme-chat-1")),
                (Some("anthropic"), literal("acme-sonnet-1")),
            ],
            "{path}"
        );
        assert_ne!(found[0].id(), found[1].id());
    }
}
