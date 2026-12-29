//! Queries in files that hold more than code: Vue, Svelte, Astro, and JSX with a lone sign.

use super::*;

const DB: &str = "import { createClient } from '@supabase/supabase-js';
export const supabase = createClient(url, key);
";

fn read_all(files: &[(&str, &str)]) -> RepoDatabase {
    let mut all = vec![("src/db.ts".to_string(), DB.to_string())];
    all.extend(files.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    SupabaseJs.read(&all)
}

fn asked(found: &RepoDatabase) -> Vec<(String, usize, Vec<String>)> {
    let of = |q: &Query| match &q.asks {
        Asks::Table { reads, .. } => (q.place.path.clone(), q.place.line, reads.names.clone()),
        Asks::Function { .. } => panic!("no function"),
    };
    found.queries.iter().map(of).collect()
}

#[test]
fn the_script_of_a_component_is_read_at_its_own_lines() {
    let vue = "<template><p>{{ rows }}</p></template>\n<script setup lang=\"ts\">\nimport { supabase } from './db';\nconst rows = await supabase.from('orders').select('id, note');\n</script>\n";
    let svelte = "<script>\nimport { supabase } from './db';\nexport const load = () => supabase.from('orders').select('due');\n</script>\n<p>text</p>\n";
    let astro = "---\nimport { supabase } from './db';\nconst a = await supabase.from('orders').select('total');\n---\n<p>text</p>\n";
    let found = read_all(&[
        ("src/A.vue", vue),
        ("src/B.svelte", svelte),
        ("src/c.astro", astro),
    ]);
    let names = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
    let mut all = asked(&found);
    all.sort();
    let expected = [
        ("src/A.vue".to_string(), 4, names(&["id", "note"])),
        ("src/B.svelte".to_string(), 3, names(&["due"])),
        ("src/c.astro".to_string(), 3, names(&["total"])),
    ];
    assert_eq!(all, expected);
    assert_eq!(found.queries_not_read, []);
}

#[test]
fn a_helper_in_a_component_is_followed() {
    let vue = "<script lang=\"ts\">\nexport const COLUMNS = 'id, note';\n</script>\n";
    let page = "import { supabase } from './db';\nimport { COLUMNS } from './A.vue';\nsupabase.from('orders').select(COLUMNS);";
    let found = read_all(&[("src/A.vue", vue), ("src/page.ts", page)]);
    assert_eq!(asked(&found)[0].2, ["id", "note"]);
}

#[test]
fn a_query_beside_the_script_is_said() {
    let svelte = "<script>\nimport { supabase } from './db';\n</script>\n{#await supabase.from('orders').select('colour') then rows}<p>{rows}</p>{/await}\n";
    let found = read_all(&[("src/B.svelte", svelte)]);
    let [one] = found.queries_not_read.as_slice() else {
        panic!("{:?}", found.queries_not_read);
    };
    assert_eq!((one.place.line, one.reason.as_str()), (4, reasons::FILE));
    assert_eq!(one.place.path, "src/B.svelte");
}

#[test]
fn a_sign_in_a_text_of_jsx_loses_no_query() {
    let page = "import { supabase } from './db';\nexport function P() {\n  const rows = supabase.from('orders').select('id');\n  return <button onClick={() => supabase.from('orders').update({ note: 1 })}>Save & close</button>;\n}\n";
    let found = read_all(&[("src/p.tsx", page)]);
    assert_eq!(found.queries.len(), 2);
    assert_eq!(found.queries_not_read, []);
}

#[test]
fn a_damaged_file_is_said_when_it_may_ask_for_something() {
    let asks =
        "import { supabase } from './db';\nsupabase.from('orders').select('id');\nconst a = ( ;";
    let lost = "import { supabase } from './db';\nconst a = \"supabase\n.from('orders');";
    let found = read_all(&[
        ("src/a.ts", asks),
        ("src/b.ts", "const a = ( ;"),
        ("src/c.ts", lost),
    ]);
    let said: Vec<&str> = found
        .queries_not_read
        .iter()
        .map(|n| n.place.path.as_str())
        .collect();
    // The query of the first file stands beside the damage and is read.
    assert_eq!(said, ["src/c.ts"]);
}
