//! #1025, from the PR 1020 review: a function the table does not list, imported from a listed
//! SDK module and called with a `model` key, is never silently dropped. It is an entry with the
//! operation not determined, as an unlisted method on a listed client is (#998). A call with no
//! `model` key, and a function from a module the table does not list, give no entry. Every
//! model id is made up (`acme-*`).

use super::*;

/// The not-determined reason of a call site's operation, or a panic naming what it was.
#[track_caller]
fn operation_reason(site: &CallSite) -> String {
    match site.operation.reason() {
        Some(reason) => reason.as_str().to_string(),
        None => panic!(
            "expected a not-determined operation, got {:?}",
            site.operation
        ),
    }
}

/// The one entry of a one-file repository, which must be an unlisted function of `module`
/// named `name`: no kind, a reason that names the function and its module.
#[track_caller]
fn unlisted_function(path: &str, source: &str, name: &str, module: &str) -> CallSite {
    let site = one(path, source);
    let reason = operation_reason(&site);
    assert!(reason.contains(&format!("`{name}`")), "{reason}");
    assert!(reason.contains(&format!("`{module}`")), "{reason}");
    assert!(
        reason.contains("is not in the table of SDK functions"),
        "{reason}"
    );
    assert!(reason.contains("not determined"), "{reason}");
    site
}

// ── JavaScript and TypeScript ───────────────────────────────────────────────────────────────

/// The issue's own case: a future non-prefixed `generateVideo` from the Vercel `ai` package.
/// The provider and model id are read from the model value, as for a listed function.
#[test]
fn an_unlisted_vercel_function_with_a_model_key_is_an_entry() {
    let src = "import { generateVideo } from \"ai\";\n\
import { openai } from \"@ai-sdk/openai\";\n\
export const film = () => generateVideo({ model: openai.video(\"acme-video\"), prompt: \"x\" });\n";
    let site = unlisted_function("src/film.ts", src, "generateVideo", "ai");
    assert_eq!(site.library, "ai");
    assert_eq!(site.model, literal("acme-video"));
    assert_eq!(provider(&site), Some("openai"));
}

/// A namespace import, a `require`, an alias and a subpath of a listed module read the same way.
#[test]
fn an_unlisted_function_reached_through_any_import_form_is_an_entry() {
    let namespace = "import * as ai from \"ai\";\n\
export const go = () => ai.acmeFuture({ model: \"acme/gateway-model\" });\n";
    let site = unlisted_function("src/a.ts", namespace, "acmeFuture", "ai");
    assert_eq!(site.model, literal("acme/gateway-model"));
    let required = "const { acmeFuture } = require(\"ai\");\n\
module.exports = () => acmeFuture({ model: \"acme-required\" });\n";
    let site = unlisted_function("src/b.js", required, "acmeFuture", "ai");
    assert_eq!(site.model, literal("acme-required"));
    let aliased = "import { acmeFuture as go } from \"@google/genai\";\n\
export const run = () => go({ model: \"acme-aliased\" });\n";
    let site = unlisted_function("src/c.ts", aliased, "acmeFuture", "@google/genai");
    assert_eq!(site.library, "@google/genai");
    assert_eq!(provider(&site), Some("google"));
    let subpath = "import { acmeStream } from \"ai/acme\";\n\
export const run = () => acmeStream({ model: \"acme-subpath\" });\n";
    let site = unlisted_function("src/d.ts", subpath, "acmeStream", "ai/acme");
    assert_eq!(site.library, "ai");
}

/// The model key may sit in the second or third argument, as for an unlisted method.
#[test]
fn an_unlisted_function_reads_its_model_from_a_later_options_object() {
    let src = "import { acmeFuture } from \"@mistralai/mistralai\";\n\
export const go = (input: string) => acmeFuture(input, { model: \"acme-second\" });\n";
    let site = unlisted_function("src/go.ts", src, "acmeFuture", "@mistralai/mistralai");
    assert_eq!(site.model, literal("acme-second"));
    assert_eq!(provider(&site), Some("mistral"));
}

/// The twin: no `model` key, no entry, whatever the function.
#[test]
fn an_unlisted_function_without_a_model_key_is_not_an_entry() {
    let src = "import { acmeFuture, generateId } from \"ai\";\n\
import * as ai from \"ai\";\n\
export const go = (input: string) => {\n  \
generateId();\n  \
acmeFuture({ prompt: input });\n  \
ai.acmeFuture({ prompt: input }, { modelName: \"acme-not-the-key\" });\n\
};\n";
    none("src/go.ts", src);
}

/// A function from a module the table does not list says nothing, `model` key or not: another
/// file of the repo or a package outside the table.
#[test]
fn a_function_from_a_module_the_table_does_not_list_is_not_an_entry() {
    let src = "import { generateVideo } from \"./lib/ai\";\n\
import { acmeFuture } from \"acme-ai\";\n\
import { generateText } from \"ai\";\n\
export const go = () => {\n  \
generateVideo({ model: \"acme-local\" });\n  \
acmeFuture({ model: \"acme-package\" });\n\
};\n";
    none("src/go.ts", src);
}

// ── Python ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn an_unlisted_python_function_with_a_model_keyword_is_an_entry() {
    let src = "from google.genai import acme_future\n\
def go():\n    \
acme_future(model=\"acme-future\", prompt=\"x\")\n";
    let site = unlisted_function("app/go.py", src, "acme_future", "google.genai");
    assert_eq!(site.library, "google.genai");
    assert_eq!(site.model, literal("acme-future"));
    assert_eq!(provider(&site), Some("google"));
}

/// A module of a listed SDK reached through `import ... as`, a submodule, and a function of an
/// SDK whose module is itself a client, imported by name.
#[test]
fn an_unlisted_python_function_reached_through_any_import_form_is_an_entry() {
    let module = "from google import genai\n\
def go():\n    \
genai.acme_future(model=\"acme-module\")\n";
    let site = unlisted_function("app/a.py", module, "acme_future", "google.genai");
    assert_eq!(site.model, literal("acme-module"));
    let aliased = "import mistralai.acme as acme\n\
def go():\n    \
acme.run_future(model=\"acme-sub\")\n";
    let site = unlisted_function("app/b.py", aliased, "run_future", "mistralai.acme");
    assert_eq!(site.library, "mistralai");
    assert_eq!(provider(&site), Some("mistral"));
    let named = "from openai import acme_future\n\
def go():\n    \
acme_future(model=\"acme-named\")\n";
    let site = unlisted_function("app/c.py", named, "acme_future", "openai");
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
}

/// The twin: no `model` keyword, no entry, and a function from a module the table does not
/// list says nothing either.
#[test]
fn an_unlisted_python_function_without_a_model_keyword_is_not_an_entry() {
    let src = "from google.genai import acme_future\n\
from google import genai\n\
def go(input):\n    \
acme_future(prompt=input)\n    \
genai.configure(api_key=\"\")\n    \
genai.acme_future(input, model_name=\"acme-not-the-key\")\n";
    none("app/go.py", src);
    let elsewhere = "from google import genai\n\
from acme_ai import generate\n\
from .lib import generate_video\n\
def go():\n    \
generate(model=\"acme-package\")\n    \
generate_video(model=\"acme-local\")\n";
    none("app/elsewhere.py", elsewhere);
}

// ── What is not an unlisted function ────────────────────────────────────────────────────────

/// A name the table lists in another role is not "not in the table": a listed client or
/// constructor called without `new`, a provider function or factory and a module's default
/// export say nothing here.
#[test]
fn a_name_the_table_lists_or_a_default_export_is_never_an_unlisted_function() {
    let src = "import { ChatOpenAI } from \"@langchain/openai\";\n\
import { createOpenAI, openai } from \"@ai-sdk/openai\";\n\
import { OpenAI } from \"openai\";\n\
import ai from \"ai\";\n\
export const go = () => {\n  \
ChatOpenAI({ model: \"acme-constructor\" });\n  \
createOpenAI({ model: \"acme-factory\" });\n  \
openai({ model: \"acme-provider-function\" });\n  \
OpenAI({ model: \"acme-client\" });\n  \
ai({ model: \"acme-default\" });\n\
};\n";
    none("src/go.ts", src);
}

/// A capitalised name of a listed Python module is a class (#872), not a function: calling it
/// with a `model` keyword is an unlisted class construction entry (#1065), not an unlisted
/// function.
#[test]
fn a_capitalised_python_name_is_a_class_not_an_unlisted_function() {
    let src = "from google.genai import AcmeFuture\n\
def go():\n    \
AcmeFuture(model=\"acme-class\")\n";
    let site = one("app/go.py", src);
    assert_eq!(site.model, literal("acme-class"));
    let reason = operation_reason(&site);
    assert!(reason.contains("the class `AcmeFuture`"), "{reason}");
    assert!(
        reason.contains("not in the table of SDK constructors"),
        "{reason}"
    );
    assert!(!reason.contains("SDK functions"), "{reason}");
}

// ── Review round 1 of PR 1034 ───────────────────────────────────────────────────────────────

/// A plain dotted import with the fully dotted call (`import google.genai`, then
/// `google.genai.f(...)`) is decided by the whole path: one function after the listed module is
/// an entry, as the same form of a listed function is a call.
#[test]
fn an_unlisted_python_function_called_through_a_plain_dotted_import_is_an_entry() {
    let src = "import google.genai\n\
def go():\n    \
google.genai.acme_future(model=\"acme-dotted\")\n";
    let site = unlisted_function("app/go.py", src, "acme_future", "google.genai");
    assert_eq!(site.library, "google.genai");
    assert_eq!(site.model, literal("acme-dotted"));
    let twin = "import google.genai\n\
def go():\n    \
google.genai.acme_future(prompt=\"x\")\n";
    none("app/twin.py", twin);
}

/// A submodule imported whole (`import mistralai.acme`) is a module, so a function of it called
/// through its full path is an entry, as through an alias. A method of something a listed
/// module exports (`mistralai.chat.complete`) stays no call.
#[test]
fn an_unlisted_python_function_of_a_submodule_imported_whole_is_an_entry() {
    let src = "import mistralai.acme\n\
def go():\n    \
mistralai.acme.run_future(model=\"acme-sub\")\n";
    let site = unlisted_function("app/go.py", src, "run_future", "mistralai.acme");
    assert_eq!(site.library, "mistralai");
    let method = "import mistralai\n\
import mistralai.acme\n\
def go():\n    \
mistralai.chat.complete(model=\"acme-small-1\", messages=[])\n    \
mistralai.acme.chat.complete(model=\"acme-small-1\", messages=[])\n";
    none("app/method.py", method);
}

/// A name the row lists as a function, imported from a subpath of its module, is not found by
/// the table (which matches the module exactly), so it is an entry with the operation not
/// determined, never dropped.
#[test]
fn a_listed_function_name_from_a_subpath_is_an_entry_not_dropped() {
    let src = "import { generateText } from \"ai/acme\";\n\
import { openai } from \"@ai-sdk/openai\";\n\
export const go = () => generateText({ model: openai(\"acme-sub\") });\n";
    let site = unlisted_function("src/go.ts", src, "generateText", "ai/acme");
    assert_eq!(site.library, "ai");
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.model, literal("acme-sub"));
}

/// One function after a module a row lists is decided by the table, whatever the file imports
/// to reach it; and `import a.b.c` imports `a.b` whole too, so a function of `a.b` named in full
/// is an entry.
#[test]
fn the_listed_module_and_the_modules_above_a_whole_import_are_modules() {
    let listed = "import google\n\
def go():\n    \
google.genai.acme_future(model=\"acme-listed\")\n";
    let site = unlisted_function("app/a.py", listed, "acme_future", "google.genai");
    assert_eq!(site.model, literal("acme-listed"));
    let above = "import mistralai.acme.deep\n\
def go():\n    \
mistralai.acme.run_future(model=\"acme-above\")\n";
    let site = unlisted_function("app/b.py", above, "run_future", "mistralai.acme");
    assert_eq!(site.model, literal("acme-above"));
}
