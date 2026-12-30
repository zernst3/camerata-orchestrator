//! Clients that come from another package of the repository.

use super::*;

const APP: &str = "import { db } from '@shop/db'; db.from('orders').select('id');";
const SHARED: &str = "import { createClient } from '@supabase/supabase-js';
    export const db = createClient(process.env.SUPABASE_URL, key);";

#[test]
fn a_file_that_needs_care_takes_no_import_away() {
    let own = [
        (
            "pnpm-workspace.yaml",
            "packages:\n  - 'apps/*'\n  - 'packages/*'\n",
        ),
        ("package.json", "{\"name\": \"shop\"}"),
        ("apps/web/package.json", "{\"name\": \"web\"}"),
        ("apps/web/src/a.ts", APP),
        (
            "packages/db/package.json",
            "{\"name\": \"@shop/db\", \"main\": \"index.ts\"}",
        ),
        ("packages/db/index.ts", SHARED),
    ];
    for more in [
        None,
        Some((
            "apps/web/src/Page.vue",
            "<script>\nexport default {}\n</script>",
        )),
    ] {
        let files: Vec<_> = own.into_iter().chain(more).collect();
        let found = read(&files);
        assert_eq!(
            found.queries.len(),
            1,
            "{more:?}: {:?}",
            found.queries_not_read
        );
    }
}
