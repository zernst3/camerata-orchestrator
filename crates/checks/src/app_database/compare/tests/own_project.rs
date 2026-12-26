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

/// The address may be the one of any project, and only the config says which one is the own.
#[test]
fn a_fixed_address_beside_edge_functions_is_left_open() {
    is_said(&asked(&[EDGE]), "abcdefgh.supabase.co");
    let folder = ("supabase/config.toml", "project_id = \"my-shop\"");
    is_said(&asked(&[EDGE, folder]), "abcdefgh.supabase.co");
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

/// The settings in JSON name the own project as those in TOML do (#1638), and so do its remotes.
#[test]
fn a_config_in_json_names_the_own_project() {
    for (file, text) in [
        (
            "supabase/config.jsonc",
            "// settings\n{ \"project_id\": \"abcdefgh\", }",
        ),
        ("supabase/config.json", "{ \"project_id\": \"abcdefgh\" }"),
        (
            "supabase/config.jsonc",
            "{ \"project_id\": \"shop\", \"remotes\": { \"live\": { \"project_id\": \"abcdefgh\" } } }",
        ),
    ] {
        let found = asked(&[EDGE, ("scripts/import.ts", OTHER), (file, text)]);
        assert_eq!(differences(&found), [FOUND], "{file}: {text}");
        is_only_open(&found, "OLD_SUPABASE_URL");
    }
    let another = "{ \"project_id\": \"qwertyuiopasdfghjklz\" }";
    is_said(
        &asked(&[("supabase/config.jsonc", another)]),
        "abcdefgh.supabase.co",
    );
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
    assert_eq!(differences(&asked(&[folder])), [FOUND]);
}

const A: &str = "create table projects (id uuid primary key, title text);";
const B: &str =
    "create table projects (id uuid primary key, budget int); create table bills (id int);
create function close_bill(bill int) returns void language sql as $$ select 1 $$;";

/// Two apps in one repository, each with the project in its own folder.
fn two_apps(client: &str, more: &[(&str, &str)]) -> Comparison {
    let mut files = vec![
        ("apps/a/supabase/migrations/0001_a.sql", A),
        ("apps/b/supabase/migrations/0001_b.sql", B),
        ("apps/a/src/a.ts", client),
    ];
    files.extend(more);
    let own = |(p, t): (&str, &str)| (p.to_string(), t.to_string());
    let files: Vec<(String, String)> = files.into_iter().map(own).collect();
    let repo = read(&files, &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

fn client_of(address: &str, code: &str) -> String {
    format!("import {{ createClient }} from '@supabase/supabase-js';\nconst db = createClient({address}, 'key');\n{code}")
}

const CONFIGS: [(&str, &str); 2] = [
    (
        "apps/a/supabase/config.toml",
        "project_id = \"aaaaaaaaaaaaaaaaaaaa\"",
    ),
    (
        "apps/b/supabase/config.toml",
        "project_id = \"bbbbbbbbbbbbbbbbbbbb\"",
    ),
];

#[test]
fn a_name_that_only_the_other_project_has_is_left_open() {
    for address in [
        "'https://aaaaaaaaaaaaaaaaaaaa.supabase.co'",
        "process.env.SUPABASE_URL!",
    ] {
        for (code, name) in [
            ("db.from('bills').select('id');", "bills"),
            (
                "db.from('projects').select('id, budget');",
                "projects.budget",
            ),
            ("db.rpc('close_bill', { bill: 1 });", "close_bill"),
        ] {
            let found = two_apps(&client_of(address, code), &CONFIGS);
            assert!(differences(&found).is_empty(), "{code} {found:?}");
            let said = reason(&found, name);
            assert!(said.contains("apps/b/supabase/"), "{code} {said}");
            assert_eq!(found.compared, 0, "{code}");
        }
        // What its own project has is compared, and what no project has is a difference.
        let code = "db.from('projects').select('id, title');";
        assert_eq!(two_apps(&client_of(address, code), &CONFIGS).compared, 1);
        let code = "db.from('projects').select('id, colour');";
        let found = two_apps(&client_of(address, code), &CONFIGS);
        assert_eq!(differences(&found), ["column projects.colour (never made)"]);
        let place = found.differences[0].schema.as_ref().map(|s| &*s.place.path);
        assert_eq!(place, Some("apps/a/supabase/migrations/0001_a.sql"));
    }
}

#[test]
fn the_host_tells_the_project_and_not_the_folder_of_the_code() {
    let address = "'https://bbbbbbbbbbbbbbbbbbbb.supabase.co'";
    let code = "db.from('bills').select('id');";
    assert_eq!(two_apps(&client_of(address, code), &CONFIGS).compared, 1);
    let code = "db.from('projects').select('title');";
    let found = two_apps(&client_of(address, code), &CONFIGS);
    assert!(reason(&found, "projects.title").contains("apps/a/supabase/"));
}

#[test]
fn code_that_belongs_to_no_project_says_so() {
    let shared = client_of(
        "process.env.SUPABASE_URL!",
        "db.from('bills').select('id');",
    );
    let found = two_apps("", &[("packages/db/index.ts", &shared)]);
    assert!(differences(&found).is_empty());
    assert_eq!((found.queries, found.compared), (1, 0));
    let said = &found.not_compared[0].reason;
    assert!(said.contains("more than one Supabase project"), "{said}");
    // A project whose folder holds no migrations: the files of the other one say nothing about it.
    let host = client_of(
        "'https://cccccccccccccccccccc.supabase.co'",
        "db.from('bills').select('id');",
    );
    let config = (
        "apps/c/supabase/config.toml",
        "project_id = \"cccccccccccccccccccc\"",
    );
    let found = two_apps("", &[("apps/c/src/c.ts", &host), config]);
    assert_eq!((found.queries, found.compared), (1, 0));
    assert!(differences(&found).is_empty());
}
