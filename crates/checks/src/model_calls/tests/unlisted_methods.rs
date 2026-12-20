//! From the round review of PR 961 (#998): a model call on a listed client is never silently
//! dropped. Video and OCR calls are entries with their kind; a method the table does not list,
//! called with a `model` key on a listed client, is an entry whose operation is not determined;
//! and a client made by a function the same file defines and returns is followed to its class.
//! Every model id is made up (`acme-*`).

use super::*;
use crate::ai_app::inventory::Operation::{Ocr, Video};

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

/// Every entry of one file as (model id, kind), sorted by model id.
fn kinds(path: &str, source: &str) -> Vec<(String, Option<Operation>)> {
    let mut out: Vec<(String, Option<Operation>)> = sites(&[(path, source)])
        .iter()
        .map(|s| (s.model.value().unwrap_or("-").to_string(), operation(s)))
        .collect();
    out.sort();
    out
}

fn want(pairs: &[(&str, Operation)]) -> Vec<(String, Option<Operation>)> {
    let mut out: Vec<(String, Option<Operation>)> = pairs
        .iter()
        .map(|(m, op)| (m.to_string(), Some(*op)))
        .collect();
    out.sort();
    out
}

// ── Video and OCR kinds ─────────────────────────────────────────────────────────────────────

#[test]
fn openai_javascript_video_create_is_a_video_entry() {
    let src = "import OpenAI from \"openai\";\n\
const client = new OpenAI();\n\
export const film = () => client.videos.create({ model: \"acme-video\", prompt: \"a lighthouse\" });\n";
    let site = one("src/film.ts", src);
    assert_eq!(operation(&site), Some(Video));
    assert_eq!(site.model, literal("acme-video"));
    assert_eq!(provider(&site), Some("openai"));
    assert_eq!(site.library, "openai");
}

#[test]
fn openai_python_video_create_and_create_and_poll_are_video_entries() {
    let src = "from openai import OpenAI\n\
client = OpenAI()\n\
def film():\n    \
client.videos.create(model=\"acme-video\", prompt=\"a lighthouse\")\n    \
client.videos.create_and_poll(model=\"acme-video-poll\", prompt=\"a lighthouse\")\n";
    assert_eq!(
        kinds("app/film.py", src),
        want(&[("acme-video", Video), ("acme-video-poll", Video)])
    );
}

#[test]
fn google_generate_videos_is_a_video_entry_in_both_languages() {
    let ts = "import { GoogleGenAI } from \"@google/genai\";\n\
const ai = new GoogleGenAI({});\n\
export const film = () => ai.models.generateVideos({ model: \"acme-video\", prompt: \"x\" });\n";
    assert_eq!(kinds("src/film.ts", ts), want(&[("acme-video", Video)]));
    let py = "from google import genai\n\
client = genai.Client()\n\
def film():\n    \
client.models.generate_videos(model=\"acme-video\", prompt=\"x\")\n    \
client.aio.models.generate_videos(model=\"acme-video-async\", prompt=\"x\")\n";
    assert_eq!(
        kinds("app/film.py", py),
        want(&[("acme-video", Video), ("acme-video-async", Video)])
    );
}

#[test]
fn vercel_video_functions_are_video_entries() {
    let src = "import { experimental_generateVideo, experimental_startVideo } from \"ai\";\n\
import { openai } from \"@ai-sdk/openai\";\n\
export async function film() {\n  \
await experimental_generateVideo({ model: openai.video(\"acme-video\"), prompt: \"x\" });\n  \
await experimental_startVideo({ model: openai.video(\"acme-video-start\"), prompt: \"x\" });\n\
}\n";
    assert_eq!(
        kinds("src/film.ts", src),
        want(&[("acme-video", Video), ("acme-video-start", Video)])
    );
    for site in sites(&[("src/film.ts", src)]) {
        assert_eq!(provider(&site), Some("openai"), "{site:#?}");
    }
}

#[test]
fn mistral_ocr_process_is_an_ocr_entry_in_both_languages() {
    let ts = "import { Mistral } from \"@mistralai/mistralai\";\n\
const mistral = new Mistral({});\n\
export const read = (document: object) => mistral.ocr.process({ model: \"acme-ocr\", document });\n";
    let site = one("src/read.ts", ts);
    assert_eq!(operation(&site), Some(Ocr));
    assert_eq!(provider(&site), Some("mistral"));
    let py = "from mistralai import Mistral\n\
mistral = Mistral(api_key=\"\")\n\
async def read(document):\n    \
mistral.ocr.process(model=\"acme-ocr\", document=document)\n    \
await mistral.ocr.process_async(model=\"acme-ocr-async\", document=document)\n";
    assert_eq!(
        kinds("app/read.py", py),
        want(&[("acme-ocr", Ocr), ("acme-ocr-async", Ocr)])
    );
}

#[test]
fn video_and_ocr_have_their_own_names_in_the_map() {
    for (op, name) in [(Video, "video"), (Ocr, "ocr")] {
        assert_eq!(
            serde_json::to_value(op).unwrap(),
            serde_json::json!(name),
            "{op:?}"
        );
    }
}

/// A kind is an enum value an older reader cannot read, so the map's schema version moved with
/// the two new kinds (the rule on `SCHEMA_VERSION`): version 4, past the version 3 that a reader
/// without them knows. The unread list moved it again to 5 (#835), and #459 and #460 to 6; the
/// exact value is pinned by `a_version_4_reader_refuses_a_map_this_build_writes` and by
/// `ai_app/inventory/stores_status_tests.rs`.
#[test]
fn the_map_schema_version_is_bumped_for_the_video_and_ocr_kinds() {
    const { assert!(crate::ai_app::inventory::SCHEMA_VERSION > 3) };
}

/// The video methods that name no model (retrieve, list, remix) stay out of the map.
#[test]
fn video_calls_with_no_model_are_not_entries() {
    let src = "import OpenAI from \"openai\";\n\
const client = new OpenAI();\n\
export async function poll(id: string) {\n  \
await client.videos.retrieve(id);\n  \
await client.videos.list();\n  \
await client.videos.remix(id, { prompt: \"x\" });\n\
}\n";
    none("src/poll.ts", src);
}

// ── An unlisted method on a listed client fails closed ──────────────────────────────────────

#[test]
fn an_unlisted_method_with_a_model_key_on_a_listed_javascript_client_is_an_entry() {
    let src = "import OpenAI from \"openai\";\n\
const client = new OpenAI();\n\
export const go = () => client.acmeFuture.generate({ model: \"acme-future\", input: \"x\" });\n";
    let site = one("src/future.ts", src);
    assert_eq!(site.model, literal("acme-future"));
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
    let reason = operation_reason(&site);
    assert!(reason.contains("`acmeFuture.generate`"), "{reason}");
    assert!(reason.contains("not determined"), "{reason}");
}

#[test]
fn an_unlisted_method_with_a_model_keyword_on_a_listed_python_client_is_an_entry() {
    let src = "from anthropic import Anthropic\n\
client = Anthropic()\n\
def go():\n    \
client.acme_future.generate(model=\"acme-future\", input=\"x\")\n";
    let site = one("app/future.py", src);
    assert_eq!(site.model, literal("acme-future"));
    assert_eq!(site.library, "anthropic");
    assert_eq!(provider(&site), Some("anthropic"));
    assert!(operation_reason(&site).contains("`acme_future.generate`"));
}

#[test]
fn an_unlisted_method_on_an_inline_client_or_a_module_client_is_an_entry() {
    let ts = "import OpenAI from \"openai\";\n\
export const go = () => new OpenAI().acmeFuture.generate({ model: \"acme-inline\" });\n";
    let site = one("src/future.ts", ts);
    assert_eq!(site.model, literal("acme-inline"));
    assert!(site.operation.value().is_none(), "{:?}", site.operation);
    let py = "import openai\n\
def go():\n    \
openai.acme_future.generate(model=\"acme-module\")\n";
    let site = one("app/future.py", py);
    assert_eq!(site.model, literal("acme-module"));
    assert_eq!(site.library, "openai");
    assert!(site.operation.value().is_none(), "{:?}", site.operation);
}

/// The model id is read as for any listed call: a constant resolves, a parameter does not.
#[test]
fn an_unlisted_method_reads_its_model_id_like_any_call() {
    let src = "import OpenAI from \"openai\";\n\
const ACME_MODEL = \"acme-const\";\n\
const client = new OpenAI();\n\
export const go = (m: string) => {\n  \
client.acmeFuture.generate({ model: ACME_MODEL });\n  \
client.acmeFuture.generate({ model: m });\n\
};\n";
    let found = sites(&[("src/future.ts", src)]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().any(|s| s.model.value() == Some("acme-const")));
    assert!(found
        .iter()
        .any(|s| s.model.value().is_none() && model_reason(s).contains("parameter")));
}

/// Hosted and mixed receivers keep the provider reasons a listed method gets.
#[test]
fn an_unlisted_method_on_a_hosted_client_says_the_provider_is_not_settled() {
    let src = "import { AzureOpenAI } from \"openai\";\n\
const client = new AzureOpenAI();\n\
export const go = () => client.acmeFuture.generate({ model: \"acme-hosted\" });\n";
    let site = one("src/future.ts", src);
    assert_eq!(provider(&site), None);
    assert!(site.operation.value().is_none());
}

/// No `model` key, no entry: listing and reading methods of a client are not model calls.
#[test]
fn an_unlisted_method_without_a_model_key_is_not_an_entry() {
    let ts = "import OpenAI from \"openai\";\n\
const client = new OpenAI();\n\
export async function admin(id: string) {\n  \
await client.files.list();\n  \
await client.models.retrieve(\"acme-model\");\n  \
await client.batches.create({ input_file_id: id, endpoint: \"/v1/responses\" });\n\
}\n";
    none("src/admin.ts", ts);
    let py = "from openai import OpenAI\n\
client = OpenAI()\n\
def admin(id):\n    \
client.files.list()\n    \
client.models.retrieve(\"acme-model\")\n";
    none("app/admin.py", py);
}

/// A method of an object that is not an SDK client is never an entry, `model` key or not.
#[test]
fn a_model_key_on_an_object_that_is_not_a_client_is_not_an_entry() {
    let src = "import OpenAI from \"openai\";\n\
import { Store } from \"./store\";\n\
const store = new Store();\n\
export const go = () => store.records.save({ model: \"acme-record\" });\n";
    none("src/store.ts", src);
}

// ── A client returned by a function the same file defines ───────────────────────────────────

#[test]
fn a_client_returned_by_a_same_file_function_is_followed() {
    for maker in [
        "function makeClient() {\n  return new OpenAI({ apiKey: process.env.ACME_KEY });\n}\n",
        "const makeClient = () => new OpenAI();\n",
        "const makeClient = function () { return new OpenAI(); };\n",
        "async function makeClient() {\n  return new OpenAI();\n}\n",
    ] {
        let src = format!(
            "import OpenAI from \"openai\";\n{maker}\
export async function ask() {{\n  \
const c = await makeClient();\n  \
return c.chat.completions.create({{ model: \"acme-chat\", messages: [] }});\n\
}}\n"
        );
        let site = one("src/ask.ts", &src);
        assert_eq!(site.model, literal("acme-chat"), "{maker}");
        // The client is known, not guessed from the call's shape: the provider is settled.
        assert_eq!(provider(&site), Some("openai"), "{maker}");
        assert_eq!(site.library, "openai", "{maker}");
    }
}

#[test]
fn a_client_returned_by_a_same_file_python_function_is_followed() {
    let src = "from anthropic import Anthropic\n\
def make_client():\n    \
return Anthropic()\n\
def ask():\n    \
c = make_client()\n    \
return c.messages.create(model=\"acme-chat\", max_tokens=8, messages=[])\n";
    let site = one("app/ask.py", src);
    assert_eq!(site.model, literal("acme-chat"));
    assert_eq!(provider(&site), Some("anthropic"));
}

/// A returned client's unlisted method still fails closed, and a method with no model key on
/// it still says nothing.
#[test]
fn a_returned_client_gets_the_fail_closed_rule_too() {
    let src = "import OpenAI from \"openai\";\n\
function makeClient() { return new OpenAI(); }\n\
const c = makeClient();\n\
export const go = () => { c.acmeFuture.generate({ model: \"acme-future\" }); c.files.list(); };\n";
    let site = one("src/go.ts", src);
    assert_eq!(site.model, literal("acme-future"));
    assert_eq!(provider(&site), Some("openai"));
}

/// When one return is a listed client and another is not one the file shows, the variable may
/// hold either: the call is listed with the provider not determined.
#[test]
fn a_function_that_may_return_something_else_leaves_the_provider_open() {
    let src = "import OpenAI from \"openai\";\n\
function makeClient(fallback: any) {\n  \
if (fallback) return fallback;\n  \
return new OpenAI();\n\
}\n\
export const ask = (f: any) => makeClient(f).chat.completions.create({ model: \"acme-chat\" });\n\
const c = makeClient(null);\n\
export const ask2 = () => c.chat.completions.create({ model: \"acme-chat-2\" });\n";
    let found = sites(&[("src/ask.ts", src)]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for site in &found {
        assert_eq!(site.library, "openai", "{site:#?}");
        assert_eq!(provider(site), None, "{site:#?}");
    }
}

/// The imported-callable case is not built (it needs its own design note): a client made by a
/// function from another file is read by the call's shape, as before, with the provider not
/// determined. It is never dropped.
#[test]
fn a_client_returned_by_an_imported_function_is_still_read_by_its_shape() {
    let src = "import { makeClient } from \"./lib/client\";\n\
const c = makeClient();\n\
export const ask = () => c.chat.completions.create({ model: \"acme-chat\", messages: [] });\n";
    let site = one("src/ask.ts", src);
    assert_eq!(site.model, literal("acme-chat"));
    assert_eq!(provider(&site), None);
    assert!(site
        .provider
        .reason()
        .is_some_and(|r| r.as_str().contains("another file")));
}

/// A same-file function that returns something other than a client stores nothing.
#[test]
fn a_function_returning_no_client_stores_nothing() {
    let src = "import OpenAI from \"openai\";\n\
function makeStore() { return new Map(); }\n\
const c = makeStore();\n\
export const go = () => c.acmeFuture.generate({ model: \"acme-future\" });\n";
    none("src/go.ts", src);
}

/// The same call made inline on the imported function's result is read the same way, never
/// dropped (#998).
#[test]
fn an_inline_call_on_an_imported_function_result_is_read_by_its_shape() {
    let src = "import { makeClient } from \"./lib/client\";\n\
export const ask = () => makeClient().chat.completions.create({ model: \"acme-chat\" });\n";
    let site = one("src/ask.ts", src);
    assert_eq!(site.model, literal("acme-chat"));
    assert!(site
        .provider
        .reason()
        .is_some_and(|r| r.as_str().contains("another file")));
}
