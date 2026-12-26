//! The project's own address is known from its Supabase settings in every format (#1638), up to the
//! workbook a client gets.

use super::support::*;
use crate::tests::client_package::{inspected, released_with};
use crate::xlsx_export::vocabulary as v;

/// The shop asks its project by its address, and a script of it asks another one.
fn shop_with(settings: (&str, &str)) -> Vec<(String, String)> {
    let mut files = changed(
        APP,
        "process.env.SUPABASE_URL",
        "'https://abcdefgh.supabase.co'",
    );
    files.push((settings.0.to_string(), settings.1.to_string()));
    files.push((
        "scripts/import.ts".to_string(),
        "import { createClient } from '@supabase/supabase-js';\n\
         const old = createClient(process.env.OLD_SUPABASE_URL, 'key');\n\
         old.from('things').select('id');\n"
            .to_string(),
    ));
    files
}

/// The lines of the app on the All problems sheet.
async fn lines_in_the_workbook(settings: (&str, &str)) -> Vec<String> {
    let files = shop_with(settings);
    let after = run(files.clone(), reviewer(&files, |_| {}).await, Vec::new()).await;
    let report = inspected(SHOP, after.findings);
    let decisions = report
        .findings
        .iter()
        .map(|f| {
            let confirmed = crate::report_export::DispositionWire {
                state: "Confirmed".to_string(),
                ..Default::default()
            };
            (crate::report_export::finding_key(f), confirmed)
        })
        .collect();
    let package = released_with(report, None, &decisions);
    let mut lines = package.column(v::ALL_PROBLEMS, v::H_LINE);
    lines.sort();
    lines
}

#[tokio::test]
async fn the_settings_in_json_give_the_problems_the_ones_in_toml_give() {
    let toml = lines_in_the_workbook(("supabase/config.toml", "project_id = \"abcdefgh\"\n")).await;
    assert_eq!(toml, ["3", "4", "5", "6", "7", "8", "9"]);
    let json = "// made by the command line\n{ \"project_id\": \"abcdefgh\", }\n";
    for file in ["supabase/config.jsonc", "supabase/config.json"] {
        assert_eq!(lines_in_the_workbook((file, json)).await, toml, "{file}");
    }
}
