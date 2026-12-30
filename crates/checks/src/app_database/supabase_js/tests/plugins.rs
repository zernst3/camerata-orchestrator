//! Clients that a plugin of the app provides.

use super::*;

const PLUGIN: &str = "import { createClient } from '@supabase/supabase-js';
export default defineNuxtPlugin(() => {
  const supabase = createClient(url, key);
  const api = reactive({ client: supabase, user: null });
  return { provide: { supabase, shop: api, api: $fetch } };
});";

fn tables(code: &str) -> (Vec<String>, usize) {
    let found = read(&[
        ("app/plugins/supabase.client.ts", PLUGIN),
        ("app/a.ts", code),
    ]);
    let named = found.queries.iter().map(|query| {
        let said = said(query);
        said.split(' ').next().unwrap_or_default().to_string()
    });
    (named.collect(), found.queries_not_read.len())
}

#[test]
fn a_client_that_a_plugin_provides() {
    for code in [
        "const { $supabase } = useNuxtApp(); $supabase.from('orders').select('id');",
        "const { $supabase: db } = useNuxtApp(); db.from('orders').select('id');",
        "useNuxtApp().$supabase.from('orders').select('id');",
        "const app = useNuxtApp(); app.$supabase.from('orders').select('id');",
        "const { $shop } = useNuxtApp(); $shop.client.from('orders').select('id');",
        "const app = useNuxtApp(); app.$shop.client.from('orders').select('id');",
        "const shop = useNuxtApp().$shop; shop.client.from('orders').select('id');",
    ] {
        assert_eq!(tables(code), (vec!["orders".to_string()], 0), "{code}");
    }
}

/// Another name, another part, or another function that gives something back.
#[test]
fn what_is_no_client_of_a_plugin_is_not_taken_for_one() {
    for code in [
        "const { $api } = useNuxtApp(); $api.from('orders').select('id');",
        "const { $store } = useNuxtApp(); $store.from('orders').select('id');",
        "const { $shop } = useNuxtApp(); $shop.user.from('orders').select('id');",
        "const { $supabase } = useOther(); $supabase.from('orders').select('id');",
    ] {
        assert_eq!(tables(code).0, Vec::<String>::new(), "{code}");
    }
}

#[test]
fn a_plugin_that_calls_provide() {
    let plugin = "import { createClient } from '@supabase/supabase-js';
export default defineNuxtPlugin((app) => { app.provide('supabase', createClient(url, key)); });";
    let code = "const { $supabase } = useNuxtApp(); $supabase.from('orders').select('id');";
    let found = read(&[("plugins/db.ts", plugin), ("pages/a.ts", code)]);
    assert_eq!(found.queries.len(), 1);
}

/// `require.resolve` looks for the same package somewhere else.
#[test]
fn a_package_that_is_looked_for_in_another_folder() {
    let code =
        "const { createClient } = require(require.resolve('@supabase/supabase-js', { paths }));
const admin = createClient(url, key);
admin.from('orders').select('id');";
    assert_eq!(read(&[("scripts/a.cjs", code)]).queries.len(), 1);
    let other = code.replace("@supabase/supabase-js", "./own-client");
    assert_eq!(read(&[("scripts/a.cjs", &other)]).queries.len(), 0);
}

/// A query is one open point, however many calls may be one of its function.
#[test]
fn many_calls_that_may_add_to_one_query() {
    let made = "import { createClient } from '@supabase/supabase-js';
const supabase = createClient(url, key);
export const rowsOf = { rows: () => supabase.from('orders').select('id') };";
    let calls = "export const a = (store) => store.rows().eq('note', 1);
export const b = (store) => store.rows().eq('note', 2);
export const c = (store) => store.rows().then(show);";
    let found = read(&[("src/store.ts", made), ("src/a.ts", calls)]);
    assert_eq!(
        found.queries[0].open,
        ["a function gives it back, and the call in src/a.ts line 1 and 1 more may add to it"]
    );
}
