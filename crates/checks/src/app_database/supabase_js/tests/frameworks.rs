//! Clients that a framework hands from one file to another, and the folders it gives a short name.

use super::*;

const DB: &str = "import { createClient } from '@supabase/supabase-js';
export const supabase = createClient(url, key);";
const LOCALS: &str = "import type { SupabaseClient } from '@supabase/supabase-js';
declare global { namespace App { interface Locals { supabase: SupabaseClient; who: string } } }
export {};";
const LAYOUT: &str = "import { createBrowserClient } from '@supabase/ssr';
export const load = async ({ data }) => {
  const supabase = createBrowserClient(url, key);
  return { supabase, user: data.user };
};";

fn count(files: &[(&str, &str)]) -> (usize, usize) {
    let found = read(files);
    (found.queries.len(), found.queries_not_read.len())
}

#[test]
fn a_folder_that_the_framework_names_is_followed() {
    let asks = |from: &str| {
        format!("import {{ supabase }} from '{from}';\nsupabase.from('orders').select('id');")
    };
    for (config, db, from) in [
        ("svelte.config.js", "src/lib/db.ts", "$lib/db"),
        ("nuxt.config.ts", "utils/db.ts", "~/utils/db"),
        ("nuxt.config.ts", "app/utils/db.ts", "@/utils/db"),
        ("nuxt.config.ts", "server/db.ts", "~~/server/db"),
    ] {
        let code = asks(from);
        let files = [(config, ""), (db, DB), ("src/a.ts", code.as_str())];
        assert_eq!(count(&files), (1, 0), "{config} {from}");
    }
    let code = asks("@/db");
    let settings = "{\"compilerOptions\":{\"baseUrl\":\".\",\"paths\":{\"@/*\":[\"src/*\"]}}}";
    let files = [
        ("jsconfig.json", settings),
        ("src/db.js", DB),
        ("src/a.js", code.as_str()),
    ];
    assert_eq!(count(&files), (1, 0));
}

#[test]
fn a_client_in_the_locals_is_read_by_their_type() {
    for code in [
        "export const load = async ({ locals: { supabase } }) => supabase.from('orders').select('id');",
        "export const load = async ({ locals }) => locals.supabase.from('orders').select('id');",
        "export const GET = async (event) => { const { supabase } = event.locals;
          return supabase.from('orders').select('id'); };",
    ] {
        let files = [("src/app.d.ts", LOCALS), ("src/routes/+page.server.ts", code)];
        assert_eq!(count(&files), (1, 0), "{code}");
    }
    let other = "export const load = async ({ locals }) => locals.who.from('orders').select('id');";
    let files = [
        ("src/app.d.ts", LOCALS),
        ("src/routes/+page.server.ts", other),
    ];
    assert_eq!(count(&files).0, 0);
}

#[test]
fn a_client_from_the_load_of_a_page_is_read() {
    for script in [
        "export let data; let { supabase } = data; $: ({ supabase } = data);",
        "export let data; $: ({ supabase, user } = data);",
        "let { data } = $props(); const supabase = data.supabase;",
        "let { data } = $props(); let { supabase } = $derived(data);",
    ] {
        let page = format!(
            "<script>\n{script}\nconst go = () => supabase.from('orders').select('id');\n</script>"
        );
        let files = [
            ("src/routes/+layout.ts", LAYOUT),
            ("src/routes/shop/+page.svelte", page.as_str()),
        ];
        assert_eq!(count(&files), (1, 0), "{script}");
    }
    let load = "export const load = async ({ parent }) => { const { supabase } = await parent();
        return { orders: await supabase.from('orders').select('id') }; };";
    let files = [
        ("src/routes/+layout.ts", LAYOUT),
        ("src/routes/shop/+page.ts", load),
    ];
    assert_eq!(count(&files), (1, 0));
}
