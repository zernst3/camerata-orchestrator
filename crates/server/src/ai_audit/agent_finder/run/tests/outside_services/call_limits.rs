//! `ARCH-OUTBOUND-TIMEOUT-1`: every call to another service has a time limit.

use super::*;

const RULE: Spec = Spec {
    id: "ARCH-OUTBOUND-TIMEOUT-1",
    kind: RuleKind::DefaultWithExceptions,
    severity: ["low", "medium"],
    folder: "outside_services",
    samples: "call_limits",
    settled_by: &[
        ("no-limit", "a call with no limit where the library has none by default"),
        ("minutes-while-waiting", "when a person waits for the answer and the only limit is the library's own one of several minutes"),
        ("shorter-default", "a library whose own documented default is shorter"),
        ("shared-client", "a limit set once on a shared client or in a function that the call goes through"),
        ("signal-handed-on", "an abort signal or a deadline handed to the call"),
        ("limit-around-it", "a limit set around the call (`asyncio.timeout`, a job's own `soft_time_limit`; also `Promise.race` with a timer around a call that only reads"),
        ("limit-at-the-service", "a client whose service sets the limit on its side, such as Supabase for its database"),
        ("nightly-job", "a background job or a build on a library with a default of minutes"),
        ("open-stream", "a stream that is meant to stay open"),
        ("own-server", "a call from the browser to the app's own server"),
        ("command-line", "a command line tool, a script that a person starts or a test"),
        ("platform-stops-it", "The hosting platform stopping the whole function isn't a limit on the call."),
        ("database", "A `pg` client counts only where the settings of the database are in the code and set no limit either"),
        ("two-right-ways", "These are correct and not a fault"),
    ],
    says: &[
        "`fetch` in Node.js and `aiohttp` give up after five",
        "A payment, an email or another service answers in seconds, so a default of minutes doesn't help a person who waits.",
        "Calls through one client are one problem with their places.",
        "Plain `fetch` in many places with no shared client is one problem for the whole app too, at low.",
        "or when `fetch` runs outside Node.js (a Supabase edge function, a Cloudflare Worker), where no page names a default",
        "the answer is \"not determined\" and no fault is asserted",
        "A call to an AI model in JavaScript, TypeScript or Python is covered by the convention on limits for calls to a model, not by this one.",
    ],
    fix: &[
        "on the shared client",
        "tell the person that the service isn't answering",
        "The hosting platform stopping the whole function isn't such a limit",
        "look that up before a payment or an order is repeated",
        "Verify by pointing the call at a test server that accepts the connection and never answers",
    ],
    sources: &[
        "axios",
        "psf/requests",
        "got",
        "undici",
        "httpx",
        "supabase",
        "abortsignal",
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
async fn a_database_whose_settings_are_not_in_the_code_is_not_settled() {
    let text = "import { Pool } from \"pg\";\n\nexport const pool = new Pool({ connectionString: process.env.DATABASE_URL });\n";
    let files: Files = vec![("src/db.ts".to_string(), text.to_string())];
    let why = "The database can have a limit of its own, and its settings are not in the code.";
    RULE.holds_what_the_code_does_not_settle(files, 3, why)
        .await;
}

#[tokio::test]
async fn fetch_outside_node_is_not_settled() {
    let text = "Deno.serve(async () => {\n  const answer = await fetch(\"https://weather.example.com/today\");\n  return Response.json(await answer.json());\n});\n";
    let files: Files = vec![(
        "supabase/functions/weather/index.ts".to_string(),
        text.to_string(),
    )];
    let why = "No page names a default time limit for fetch in a Supabase edge function.";
    RULE.holds_what_the_code_does_not_settle(files, 2, why)
        .await;
}

#[tokio::test]
async fn a_client_from_a_package_that_is_not_there_is_not_settled() {
    let text = "import { crm } from \"@acme/clients\";\n\nexport const contact = (id: string) => crm.get(`/contacts/${id}`);\n";
    let files: Files = vec![("src/crm.ts".to_string(), text.to_string())];
    let why = "The shared client is in a package that is not in the code.";
    RULE.holds_what_the_code_does_not_settle(files, 3, why)
        .await;
}

#[tokio::test]
async fn a_go_call_without_its_context_is_reported_by_the_older_rule() {
    let older = "GO-CONTEXT-PROPAGATION-1";
    let text = "package pay\n\nfunc Charge(url string) error {\n	_, err := http.Post(url, \"application/json\", nil)\n	return err\n}\n";
    assert_eq!(
        RULE.beside(older, "internal/pay/client.go", text, 4).await,
        older
    );
}

#[tokio::test]
async fn a_grpc_call_that_drops_its_deadline_is_reported_by_the_older_rule() {
    let older = "GO-GRPC-CONTEXT-DEADLINES-1";
    let text = "package orders\n\nfunc (s *Server) Place(ctx context.Context, r *pb.Order) (*pb.Placed, error) {\n	return s.stock.Reserve(context.Background(), r.Item)\n}\n";
    assert_eq!(
        RULE.beside(older, "internal/orders/service.go", text, 4)
            .await,
        older
    );
}

#[tokio::test]
async fn an_axum_app_without_limits_is_reported_by_the_older_rule() {
    let older = "RUST-AXUM-TIMEOUT-LIMITS-1";
    let text = "fn app() -> Router {\n    Router::new().route(\"/quote\", post(quote))\n}\n";
    assert_eq!(RULE.beside(older, "src/main.rs", text, 2).await, older);
}
