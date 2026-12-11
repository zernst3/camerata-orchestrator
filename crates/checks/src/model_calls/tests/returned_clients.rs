//! Round 1 review of PR 1020 (#998): every returned-client behaviour the extractor claims, and
//! the Python calls on a value the file does not settle. A client returned by a same-file
//! function is followed through other same-file functions (4 deep), through a variable it is
//! stored in, past `null`, `undefined` and `None`; a name defined twice is not followed. The
//! result of a call the file does not settle (a same-file function with an unsettled return, or
//! an imported function: the EM ruling on the design note) is read by the call's shape, never
//! dropped; an imported class stays an object that is not an SDK's (#872). Every model id is
//! made up (`acme-*`).

use super::*;

/// The provider reason of the shape rule: the client is made somewhere the file does not show.
#[track_caller]
fn read_by_shape(site: &CallSite) {
    assert_eq!(provider(site), None, "{site:#?}");
    let reason = site.provider.reason().expect("a reason").as_str();
    assert!(reason.contains("another file"), "{reason}");
}

// ── Review item 1: Python inline call on an unsettled same-file return ──────────────────────

#[test]
fn python_an_inline_call_on_a_function_whose_return_is_not_settled_is_read_by_its_shape() {
    let src = "from .settings import settings\n\
def get_client():\n    \
return settings.client\n\
def ask():\n    \
return get_client().chat.completions.create(model=\"acme-chat\", messages=[])\n";
    let site = one("app/ask.py", src);
    assert_eq!(site.model, literal("acme-chat"));
    read_by_shape(&site);
}

#[test]
fn python_twin_an_inline_one_segment_or_modelless_call_on_it_is_not_an_entry() {
    let src = "from .settings import settings\n\
def get_client():\n    \
return settings.client\n\
def ask():\n    \
get_client().create(model=\"acme-chat\")\n    \
get_client().chat.completions.create(messages=[])\n";
    none("app/ask.py", src);
}

// ── Review item 4: Python imported callables (EM ruling, option 1) ──────────────────────────

#[test]
fn python_a_stored_result_of_an_imported_function_is_read_by_its_shape() {
    let src = "from .lib.ai import make_client\n\
c = make_client()\n\
def ask():\n    \
return c.chat.completions.create(model=\"acme-chat\", messages=[])\n";
    let site = one("app/ask.py", src);
    assert_eq!(site.model, literal("acme-chat"));
    read_by_shape(&site);
}

#[test]
fn python_an_inline_call_on_an_imported_function_is_read_by_its_shape() {
    let src = "import acme_ai\n\
def ask():\n    \
return acme_ai.make_client().chat.completions.create(model=\"acme-chat\", messages=[])\n";
    let site = one("app/ask.py", src);
    assert_eq!(site.model, literal("acme-chat"));
    read_by_shape(&site);
}

/// The class twin keeps #872's ruling: an imported class that is not an SDK's makes an object
/// whose methods are known not to be model calls.
#[test]
fn python_twin_an_imported_class_still_makes_an_object_that_is_not_a_client() {
    let src = "from acme.mail import Mailer\n\
m = Mailer()\n\
def send():\n    \
m.chat.completions.create(model=\"acme-chat\", messages=[])\n    \
Mailer().chat.completions.create(model=\"acme-chat\", messages=[])\n";
    none("app/send.py", src);
}

/// A variable that holds an SDK client in one branch and an imported function's result in the
/// other may hold either: the provider is not settled, as for an imported class.
#[test]
fn python_a_client_or_an_imported_functions_result_leaves_the_provider_open() {
    let src = "from openai import OpenAI\n\
from .lib.ai import make_other\n\
def ask(flag):\n    \
if flag:\n        \
client = OpenAI()\n    \
else:\n        \
client = make_other()\n    \
return client.chat.completions.create(model=\"acme-chat\", messages=[])\n";
    let site = one("app/ask.py", src);
    assert_eq!(site.library, "openai");
    let reason = site.provider.reason().expect("not determined").as_str();
    assert!(reason.contains("another object"), "{reason}");
}

// ── Review item 3: the returned-client behaviours, each asserted ────────────────────────────

/// (a) A return that calls another same-file function is followed, 4 functions deep.
#[test]
fn a_client_returned_through_other_same_file_functions_is_followed() {
    let ts = "import OpenAI from \"openai\";\n\
function f4() { return new OpenAI(); }\n\
function f3() { return f4(); }\n\
function f2() { return f3(); }\n\
function f1() { return f2(); }\n\
const c = f1();\n\
export const ask = () => c.chat.completions.create({ model: \"acme-chat\" });\n";
    assert_eq!(provider(&one("src/ask.ts", ts)), Some("openai"));
    let py = "from anthropic import Anthropic\n\
def f4():\n    return Anthropic()\n\
def f3():\n    return f4()\n\
def f2():\n    return f3()\n\
def f1():\n    return f2()\n\
c = f1()\n\
def ask():\n    return c.messages.create(model=\"acme-chat\", max_tokens=8, messages=[])\n";
    assert_eq!(provider(&one("app/ask.py", py)), Some("anthropic"));
}

/// (a) One function further is past the stop: the client is not followed, and the call is read
/// by its shape.
#[test]
fn a_client_returned_five_functions_deep_is_not_followed() {
    let ts = "import OpenAI from \"openai\";\n\
function f5() { return new OpenAI(); }\n\
function f4() { return f5(); }\n\
function f3() { return f4(); }\n\
function f2() { return f3(); }\n\
function f1() { return f2(); }\n\
const c = f1();\n\
export const ask = () => c.chat.completions.create({ model: \"acme-chat\" });\n";
    read_by_shape(&one("src/ask.ts", ts));
    let py = "from openai import OpenAI\n\
def f5():\n    return OpenAI()\n\
def f4():\n    return f5()\n\
def f3():\n    return f4()\n\
def f2():\n    return f3()\n\
def f1():\n    return f2()\n\
c = f1()\n\
def ask():\n    return c.chat.completions.create(model=\"acme-chat\", messages=[])\n";
    read_by_shape(&one("app/ask.py", py));
}

/// (b) A client stored in a variable inside the function and returned by name is followed, even
/// when the function is defined after the call that stores its result (the second pass).
#[test]
fn a_client_stored_inside_the_function_and_returned_by_name_is_followed() {
    let ts = "import OpenAI from \"openai\";\n\
const c = makeClient();\n\
export const ask = () => c.chat.completions.create({ model: \"acme-chat\" });\n\
function makeClient() {\n  const client = new OpenAI();\n  return client;\n}\n";
    assert_eq!(provider(&one("src/ask.ts", ts)), Some("openai"));
    let py = "from anthropic import Anthropic\n\
def ask():\n    \
c = make_client()\n    \
return c.messages.create(model=\"acme-chat\", max_tokens=8, messages=[])\n\
def make_client():\n    \
client = Anthropic()\n    \
return client\n";
    assert_eq!(provider(&one("app/ask.py", py)), Some("anthropic"));
}

/// (c) `null`, `undefined` and `None` are no object: the provider stays the SDK's own.
#[test]
fn a_null_undefined_or_none_return_is_skipped() {
    for empty in ["null", "undefined"] {
        let ts = format!(
            "import OpenAI from \"openai\";\n\
function makeClient(key?: string) {{\n  if (!key) return {empty};\n  return new OpenAI();\n}}\n\
const c = makeClient(process.env.ACME_KEY);\n\
export const ask = () => c!.chat.completions.create({{ model: \"acme-chat\" }});\n"
        );
        assert_eq!(provider(&one("src/ask.ts", &ts)), Some("openai"), "{empty}");
    }
    let py = "from anthropic import Anthropic\n\
def make_client(key):\n    \
if not key:\n        \
return None\n    \
return Anthropic()\n\
c = make_client(\"x\")\n\
def ask():\n    return c.messages.create(model=\"acme-chat\", max_tokens=8, messages=[])\n";
    assert_eq!(provider(&one("app/ask.py", py)), Some("anthropic"));
}

/// (d) A name the file defines twice is not followed: no client is guessed, and the call is
/// read by its shape.
#[test]
fn a_function_name_defined_twice_is_not_followed() {
    let ts = "import OpenAI from \"openai\";\n\
import Anthropic from \"@anthropic-ai/sdk\";\n\
export function a() { function makeClient() { return new OpenAI(); } return makeClient; }\n\
export function b() { function makeClient() { return new Anthropic(); } return makeClient; }\n\
const c = makeClient();\n\
export const ask = () => c.chat.completions.create({ model: \"acme-chat\" });\n";
    read_by_shape(&one("src/ask.ts", ts));
    let py = "import os\n\
from openai import OpenAI\n\
from anthropic import Anthropic\n\
if os.getenv(\"ACME_VENDOR\") == \"a\":\n    \
def make_client():\n        return OpenAI()\n\
else:\n    \
def make_client():\n        return Anthropic()\n\
c = make_client()\n\
def ask():\n    return c.chat.completions.create(model=\"acme-chat\", messages=[])\n";
    read_by_shape(&one("app/ask.py", py));
}

/// (e) Python: an inline call, an `async def` read through `await` and a decorated `def`.
#[test]
fn python_inline_async_and_decorated_factories_are_followed() {
    let inline = "from anthropic import Anthropic\n\
def make_client():\n    return Anthropic()\n\
def ask():\n    \
return make_client().messages.create(model=\"acme-inline\", max_tokens=8, messages=[])\n";
    let site = one("app/ask.py", inline);
    assert_eq!(site.model, literal("acme-inline"));
    assert_eq!(provider(&site), Some("anthropic"));
    let awaited = "from anthropic import AsyncAnthropic\n\
async def make_client():\n    return AsyncAnthropic()\n\
async def ask():\n    \
c = await make_client()\n    \
return await c.messages.create(model=\"acme-async\", max_tokens=8, messages=[])\n";
    let site = one("app/ask.py", awaited);
    assert_eq!(site.model, literal("acme-async"));
    assert_eq!(provider(&site), Some("anthropic"));
    let decorated = "from functools import lru_cache\n\
from anthropic import Anthropic\n\
@lru_cache\n\
def make_client():\n    return Anthropic()\n\
def ask():\n    \
c = make_client()\n    \
return c.messages.create(model=\"acme-cached\", max_tokens=8, messages=[])\n";
    let site = one("app/ask.py", decorated);
    assert_eq!(site.model, literal("acme-cached"));
    assert_eq!(provider(&site), Some("anthropic"));
}
