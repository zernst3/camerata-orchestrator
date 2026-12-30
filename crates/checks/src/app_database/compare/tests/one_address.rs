//! One address from one setting is the project of the files, however the code takes it.

use super::*;

const TABLE: &str = "create table projects (id uuid primary key, total int);";
const WRONG: &str = "column projects.budget (never made)";
const IMPORT: &str = "import { createClient } from '@supabase/supabase-js';\n";

fn asked(files: &[(&str, &str)]) -> Comparison {
    let mut all = vec![("supabase/migrations/0001_a.sql", TABLE)];
    all.extend(files);
    let own = all.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    let repo = read(&own.collect::<Vec<_>>(), &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

const APP: &str = "const app = createClient(process.env.NEXT_PUBLIC_SUPABASE_URL!, key);
app.from('projects').select('id');";

/// A script that takes its address in another way than the app.
fn beside(address: &str) -> Vec<String> {
    let app = format!("{IMPORT}{APP}");
    let other = format!(
        "{IMPORT}{address}\nconst db = createClient(url, key); db.from('projects').select('budget');"
    );
    let settings = "export const env = {
      SUPABASE_URL: process.env.SUPABASE_URL ?? '', analytics: process.env.ANALYTICS_SUPABASE_URL };";
    let found = asked(&[
        ("src/a.ts", &app),
        ("src/b.ts", &other),
        ("src/env.ts", settings),
    ]);
    let open = found.not_compared.iter().map(|one| one.reason.clone());
    differences(&found).into_iter().chain(open).collect()
}

#[test]
fn a_default_a_trim_and_a_file_of_settings_change_no_address() {
    for address in [
        "const url = (process.env.SUPABASE_URL ?? 'https://abcd.supabase.co').trim();",
        "const url = process.env.SUPABASE_URL || process.env.NEXT_PUBLIC_SUPABASE_URL;",
        "import { env } from './env'; const url = env.SUPABASE_URL;",
        "const url = readFileSync('.env', 'utf8').match(/SUPABASE_URL=(.*)/)[1];",
        "const url = process.env.SUPABASE_URL!.replace(/\\/$/, '');",
    ] {
        assert_eq!(beside(address), [WRONG], "{address}");
    }
}

#[test]
fn an_address_with_a_name_of_its_own_stays_another_project() {
    for address in [
        "const url = (process.env.ANALYTICS_SUPABASE_URL ?? '').trim();",
        "import { env } from './env'; const url = env.analytics;",
        "const url = old ? process.env.ANALYTICS_SUPABASE_URL : process.env.SUPABASE_URL;",
    ] {
        let found = beside(address);
        assert!(found.len() == 1 && found != [WRONG], "{address}: {found:?}");
    }
}
