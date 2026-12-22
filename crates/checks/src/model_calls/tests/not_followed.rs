//! [`NOT_FOLLOWED`] is what the AI coverage statement (#725) prints under "Not covered" for a
//! repository whose map was built. Each line is pinned here against the extractor: a call of that
//! kind has no entry, so the line is true. A line removed from the list, or a kind the extractor
//! starts to read, fails here.

use super::*;

/// The call shape every case below hides in a place the extractor does not read: a plain OpenAI
/// client and a call that names its model.
const CALL: &str = "import OpenAI from \"openai\";\n\
                    const client = new OpenAI();\n\
                    client.chat.completions.create({ model: \"acme-large-2\", messages });\n";

#[track_caller]
fn listed(line: &str) {
    assert!(
        NOT_FOLLOWED.contains(&line),
        "{line:?} is not in NOT_FOLLOWED: {NOT_FOLLOWED:?}"
    );
}

#[test]
fn the_statement_lists_exactly_these_lines() {
    assert_eq!(
        NOT_FOLLOWED,
        [
            "code in languages other than JavaScript, TypeScript and Python",
            "calls to a model API made with plain HTTP to a host the provider table does not list, \
             such as a proxy",
            "the script blocks of .vue, .svelte and .astro files",
            "Jupyter notebook cells",
            "calls on a client imported from another file that name no model, because imports \
             are not followed",
            "test code and vendored or built code",
        ]
    );
}

#[test]
fn a_call_in_another_language_has_no_entry() {
    listed("code in languages other than JavaScript, TypeScript and Python");
    one("src/ai.ts", CALL);
    none("src/ai.go", CALL);
    none("lib/ai.rb", CALL);
}

#[test]
fn a_plain_http_call_through_a_proxy_host_has_no_entry() {
    listed(
        "calls to a model API made with plain HTTP to a host the provider table does not list, \
         such as a proxy",
    );
    let call = |host: &str| {
        format!(
            "await fetch(\"https://{host}/v1/chat/completions\", {{\n\
               method: \"POST\",\n\
               body: JSON.stringify({{ model: \"acme-large-2\", messages }}),\n\
             }});\n"
        )
    };
    none("src/ai.ts", &call("llm.acme-proxy.example"));
    // Its twin goes to a provider's own host and is listed.
    one("src/ai.ts", &call("api.openai.com"));
}

#[test]
fn a_call_in_a_component_script_block_has_no_entry() {
    listed("the script blocks of .vue, .svelte and .astro files");
    for path in ["src/Chat.vue", "src/Chat.svelte", "src/pages/chat.astro"] {
        none(path, &format!("<script>\n{CALL}</script>\n"));
    }
}

#[test]
fn a_call_in_a_notebook_has_no_entry() {
    listed("Jupyter notebook cells");
    none(
        "notebooks/try.ipynb",
        r#"{"cells":[{"cell_type":"code","source":["from openai import OpenAI\n","client = OpenAI()\n","client.chat.completions.create(model=\"acme-large-2\", messages=[])\n"]}]}"#,
    );
}

#[test]
fn a_call_on_an_imported_client_that_names_no_model_has_no_entry() {
    listed(
        "calls on a client imported from another file that name no model, because imports are \
         not followed",
    );
    none(
        "src/chat.ts",
        "import { client } from \"./lib/ai\";\n\
         client.chat.completions.create({ messages });\n",
    );
    // Its twin names a model and is listed, by its shape.
    one(
        "src/chat.ts",
        "import { client } from \"./lib/ai\";\n\
         client.chat.completions.create({ model: \"acme-large-2\", messages });\n",
    );
}

#[test]
fn test_vendored_and_built_code_has_no_entry() {
    listed("test code and vendored or built code");
    none("src/__tests__/ai.test.ts", CALL);
    none("node_modules/acme-ai/index.js", CALL);
    none("dist/ai.js", CALL);
}
