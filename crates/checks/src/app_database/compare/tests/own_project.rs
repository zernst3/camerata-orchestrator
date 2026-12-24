//! Which project a client asks: the own one is compared, and any other is said.

use super::*;

const TABLE: &str = "create table projects (id uuid primary key, budget_total int);";
const APP: &str = "import { createClient } from '@supabase/supabase-js';
export const supabase = createClient('https://abcdefgh.supabase.co', 'key');
supabase.from('projects').select('id, budget');";
const FUNCTION: &str = "import { createClient } from 'https://esm.sh/@supabase/supabase-js@2';
const admin = createClient(Deno.env.get('SUPABASE_URL')!, Deno.env.get('SUPABASE_SERVICE_ROLE_KEY')!);
admin.from('projects').select('id');";
const OTHER: &str = "import { createClient } from '@supabase/supabase-js';
const old = createClient(process.env.OLD_SUPABASE_URL!, 'key');
old.from('things').select('id');";

fn asked(more: &[(&str, &str)]) -> Comparison {
    let mut files = vec![
        ("supabase/migrations/0001_a.sql", TABLE),
        ("src/integrations/supabase/client.ts", APP),
    ];
    files.extend(more);
    let own = |(p, t): (&str, &str)| (p.to_string(), t.to_string());
    let files: Vec<(String, String)> = files.into_iter().map(own).collect();
    let repo = read(&files, &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

const EDGE: (&str, &str) = ("supabase/functions/sync/index.ts", FUNCTION);
const FOUND: &str = "column projects.budget (never made)";

fn is_said(found: &Comparison, address: &str) {
    assert!(differences(found).is_empty(), "{found:?}");
    let words = format!("the address `{address}`, which may be another project");
    let mut all = found.not_compared.iter();
    assert!(all.any(|n| n.reason.contains(&words)), "{found:?}");
}

#[test]
fn a_fixed_address_beside_edge_functions_is_the_own_project() {
    let found = asked(&[EDGE]);
    assert_eq!(differences(&found), [FOUND]);
    assert_eq!((found.queries, found.compared), (2, 2));
}

#[test]
fn a_second_address_leaves_it_open_unless_the_config_names_the_own_one() {
    let host = "abcdefgh.supabase.co";
    is_said(&asked(&[EDGE, ("scripts/import.ts", OTHER)]), host);
    // An app that takes its own address from the environment may well ask another one here.
    is_said(&asked(&[("src/server.ts", FUNCTION)]), host);
    let config = (
        "supabase/config.toml",
        "project_id = \"abcdefgh\"\n\n[api]\n",
    );
    let found = asked(&[EDGE, ("scripts/import.ts", OTHER), config]);
    assert_eq!(differences(&found), [FOUND]);
    is_only_open(&found, "OLD_SUPABASE_URL");
    let found = asked(&[("src/server.ts", FUNCTION), config]);
    assert_eq!(differences(&found), [FOUND]);
}

fn is_only_open(found: &Comparison, address: &str) {
    let [only] = found.not_compared.as_slice() else {
        panic!("{:?}", found.not_compared);
    };
    assert!(only.reason.contains(address), "{only:?}");
}

#[test]
fn a_config_that_names_another_project_leaves_it_open() {
    let config = "project_id = \"qwertyuiopasdfghjklz\"";
    let config = ("supabase/config.toml", config);
    is_said(&asked(&[config]), "abcdefgh.supabase.co");
    is_said(&asked(&[EDGE, config]), "abcdefgh.supabase.co");
    // Without a link it is the name of a folder and names no project.
    let folder = ("supabase/config.toml", "project_id = \"my-shop\"");
    assert_eq!(differences(&asked(&[EDGE, folder])), [FOUND]);
}
