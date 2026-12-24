//! `ARCH-DB-CONNECTION-REUSE-1`: database connections are shared and limited.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-DB-CONNECTION-REUSE-1",
    kind: RuleKind::DefaultWithExceptions,
    severity: ["medium", "high"],
    folder: "more_than_one_server",
    samples: "db_connections",
    settled_by: &[
        (
            "one-per-request",
            "a new connection, client or pool for every request, job or message",
        ),
        ("pool-in-a-function", "in a function that it calls"),
        (
            "serverless-direct",
            "serverless functions connect straight to the database with no pooler and no limit",
        ),
        (
            "http-client",
            "a client that talks HTTP, such as the Supabase client",
        ),
        ("framework-managed", "connections that a framework manages"),
        (
            "script",
            "a script, a migration, a command or a job on a schedule that opens one connection and ends",
        ),
        (
            "nightly-route",
            "a job on a schedule that opens one connection and ends",
        ),
        (
            "two-right-ways",
            "one pool, or one client that keeps a pool of its own, that is made once in a module and reused",
        ),
        ("pooler-per-request", "on serverless or edge hosting, a connection for each request that goes through a pooler"),
        ("file-database", "a database in a file, such as SQLite"),
    ],
    says: &[
        "a connection that is borrowed from the pool and given back, also when the driver does this behind a new object",
        "not on Cloudflare Workers, where the client belongs in the handler, behind a pooler",
        "a language whose programs end with each request, such as PHP",
        "On a server that keeps running, a pool with no limit of its own is no fault when its library sets one.",
        "the answer is \"not determined\" and no fault is asserted",
    ],
    fix: &[
        "Open one pool when the app starts",
        "use the provider's pooler address and a small limit for each instance",
        "On Cloudflare Workers, create the client inside the handler instead",
        "in transaction mode some poolers need prepared statements turned off",
        "Verify by sending two hundred requests at once in a test environment, never on the live database",
    ],
    sources: &[
        "node-postgres",
        "runtime-config-connection",
        "supabase.com",
        "hyperdrive",
        "djangoproject",
    ],
};

#[tokio::test]
async fn the_rule_has_its_shape_its_fix_and_its_sources() {
    RULE.has_its_shape().await;
}

#[test]
fn every_line_of_the_brief_has_a_planted_case_and_a_right_twin_in_both_languages() {
    RULE.has_a_planted_case_and_a_right_twin_for_every_line();
}

#[tokio::test]
async fn the_finder_is_sent_the_words_that_settle_each_case_by_default() {
    RULE.is_sent_to_the_finder_by_default().await;
}

#[tokio::test]
async fn a_planted_case_is_one_problem_and_the_right_twin_is_none() {
    RULE.reports_one_problem_and_nothing_for_the_right_twin()
        .await;
}

#[test]
fn no_checker_reports_a_right_twin() {
    RULE.has_right_twins_that_no_checker_reports();
}

#[tokio::test]
async fn the_text_stays_short_enough_to_send_with_every_part() {
    RULE.stays_short().await;
}

#[tokio::test]
async fn where_the_address_leads_is_not_guessed() {
    let files: Files = vec![
        (
            "src/db.ts".to_string(),
            "import { Pool } from \"pg\";\n\nexport const pool = new Pool({ connectionString: process.env.DATABASE_URL });\n".to_string(),
        ),
        ("vercel.json".to_string(), "{ \"regions\": [\"fra1\"] }\n".to_string()),
    ];
    let why = "The address comes from the environment, so it may be a pooler.";
    RULE.holds_what_the_code_does_not_settle(files, 3, why)
        .await;
}

#[tokio::test]
async fn an_entity_framework_context_is_reported_by_the_older_rule() {
    let older = "CSHARP-EFCORE-DBCONTEXT-SCOPED-1";
    let text = "public static void Add(IServiceCollection services, string address)\n{\n    services.AddTransient(_ => new ShopContext(address));\n}\n";
    assert_eq!(RULE.beside(older, "src/Setup.cs", text, 3).await, older);
}

#[tokio::test]
async fn a_connection_for_every_request_in_sqlx_is_reported_by_the_new_rule() {
    let text = "pub async fn orders(url: &str) -> sqlx::Result<Vec<Order>> {\n    let mut db = PgConnection::connect(url).await?;\n    sqlx::query_as(\"select id from orders\").fetch_all(&mut db).await\n}\n";
    RULE.reports_beside_a_rule_that_only_describes_a_choice(
        "RUST-SQLX-CONNECTION-POOL-SIZED-1",
        "sqlx",
        "src/orders.rs",
        text,
        2,
    )
    .await;
}
