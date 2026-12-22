//! Deno imports of a model SDK (#723): the specifier forms an edge function uses bind the SDK the
//! same way a bare npm import does, so the calls on its clients are entries.

use super::*;

/// One call through a client of the SDK `default` imports from `specifier`.
fn openai_call(specifier: &str) -> String {
    format!(
        "import OpenAI from \"{specifier}\";\n\
         const client = new OpenAI({{ apiKey: Deno.env.get(\"ACME_KEY\") }});\n\
         Deno.serve(async () => Response.json(await client.chat.completions.create({{ model: \"acme-chat-1\", messages: [] }})));\n"
    )
}

#[test]
fn every_deno_specifier_form_of_an_sdk_binds_it() {
    for specifier in [
        "npm:openai@4",
        "jsr:@openai/openai",
        "jsr:@openai/openai@^4.52.0",
        "https://esm.sh/openai@4.20.0",
        "https://esm.sh/v135/openai@4.20.0",
        "https://esm.sh/stable/openai@4.20.0",
        "https://esm.sh/openai@4.20.0?target=deno",
        "https://esm.sh/*openai@4.20.0",
        "https://cdn.jsdelivr.net/npm/openai@4/+esm",
        "https://unpkg.com/openai@4.20.0?module",
        "https://ga.jspm.io/npm:openai@4.20.0/index.mjs",
        "https://deno.land/x/openai@v4.24.0/mod.ts",
    ] {
        let found = sites(&[("supabase/functions/chat/index.ts", &openai_call(specifier))]);
        assert_eq!(found.len(), 1, "{specifier}: {found:#?}");
        assert_eq!(found[0].library, "openai", "{specifier}");
        assert_eq!(provider(&found[0]), Some("openai"), "{specifier}");
        assert_eq!(found[0].model, literal("acme-chat-1"), "{specifier}");
    }
}

/// A scoped SDK through a pinned esm.sh build with a query.
#[test]
fn a_scoped_sdk_through_a_pinned_cdn_build_binds_it() {
    let site = one(
        "supabase/functions/classify/index.ts",
        "import Anthropic from \"https://esm.sh/stable/@anthropic-ai/sdk@0.30.0?target=deno\";\n\
         const anthropic = new Anthropic();\n\
         Deno.serve(async () => Response.json(await anthropic.messages.create({ model: \"acme-2\", max_tokens: 5, messages: [] })));\n",
    );
    assert_eq!(site.library, "@anthropic-ai/sdk");
    assert_eq!(provider(&site), Some("anthropic"));
}

/// Look-alikes bind nothing: a JSR package of another scope, `deno.land/x/ai` (another project
/// than the Vercel AI SDK) and an esm.sh package whose name only starts like an SDK's.
#[test]
fn a_deno_look_alike_binds_no_sdk() {
    for specifier in [
        "jsr:@acme/openai",
        "https://esm.sh/openai-notes@1.0.0",
        "https://esm.sh/v135/openai-notes@1.0.0",
    ] {
        none(
            "supabase/functions/chat/index.ts",
            &format!(
                "import OpenAI from \"{specifier}\";\nconst c = new OpenAI();\nc.notes.create({{ title: \"x\" }});\n"
            ),
        );
    }
    none(
        "supabase/functions/gen/index.ts",
        "import { generateText } from \"https://deno.land/x/ai/mod.ts\";\ngenerateText({ prompt: \"x\" });\n",
    );
}
