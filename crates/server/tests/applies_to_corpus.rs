//! Rank 7: the real corpus's `applies_to` declarations. Every scoped rule is a possible recall
//! loss, so the set is pinned: adding a scope to another rule fails this test until the rule is
//! reviewed and added to `REVIEWED`, with files that must still be sent to it.
//!
//! No model, no network: this drives the production router (`scan_routing`) over the production
//! corpus loader.

use camerata_server::scan_routing::{audit_rules, files_for_rule};

/// The families of scoped rule, each with the files it MUST still be sent (the surfaces the
/// rule's own text reads, including the non-SQL migration tools that embed SQL) and a file it must
/// NOT be sent (the saving).
#[derive(Clone, Copy)]
enum Family {
    /// CREATE POLICY / FUNCTION / VIEW / TABLE statements.
    SqlStatements,
    /// A value in the Supabase settings file (or the Terraform that sets it).
    SupabaseConfig,
    /// Pipeline definition files of any CI system.
    CiPipelines,
    /// Files with `uses:` lines: workflows and composite actions of GitHub, Gitea and Forgejo.
    ActionReferences,
    /// Workflow files alone: only they can set the rights of the job's token.
    Workflows,
    /// Code that reads a list of records through a query builder, an ORM or raw SQL.
    ListQueries,
    /// ECMAScript files that use a React effect hook.
    ReactEffects,
    /// ECMAScript files with async functions or promise chains.
    AsyncCode,
    /// Terraform and OpenTofu configuration files.
    Terraform,
    /// Code that can answer a user over the web, in any server language.
    ServerCode,
    /// Code in a language for which the parallel rule's fix names a way to run calls together.
    ConcurrentCode,
    /// App code that asks the database for tables and columns, and the files that define them.
    AppAndSchema,
    /// Files that change a database: SQL, a Prisma schema and migrations written in code.
    Migrations,
    /// Code in any language that can call a service, a database or a file.
    CallingCode,
    /// Code with an event loop or async handlers. Python has a rule of its own for blocking calls
    /// and is sent for the lock that all requests share.
    EventLoopCode,
    /// Pages, server code and database rules, where a check may stand only in the page.
    PageAndServer,
    /// Code of a page in any of the frontend frameworks.
    BrowserPages,
    /// Code of a React app.
    ReactApp,
}

impl Family {
    /// `(path, content)` pairs that must be sent.
    fn must_send(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Family::SqlStatements => vec![
                ("db/migrations/0003_fix.sql", "select 1;"),
                ("supabase/schemas/public.sql", ""),
                ("apps/web/supabase/config.toml", ""),
                // TypeORM / Knex / Kysely migration in TypeScript.
                (
                    "src/migrations/1700000000000-AddPolicy.ts",
                    "await queryRunner.query(`CREATE POLICY p ON t USING (true)`);",
                ),
                // Rails migration with a heredoc.
                (
                    "db/migrate/20240101120000_add_rls.rb",
                    "execute <<~SQL\n  ALTER TABLE t ENABLE ROW LEVEL SECURITY;\nSQL\n",
                ),
                // Alembic / Django RunSQL.
                (
                    "alembic/versions/0004_fn.py",
                    "op.execute(\"CREATE OR REPLACE FUNCTION f() RETURNS int SECURITY DEFINER ...\")",
                ),
                // A supabase-js admin script in a path no glob names: only the text admits it.
                (
                    "scripts/bootstrap.mjs",
                    "await sql`GRANT ALL ON storage.objects TO anon`;",
                ),
                // A Rust sqlx migration helper and a Go embed.
                ("src/store/boot.rs", "sqlx::query(\"create view v as select 1\")"),
                ("internal/db/setup.go", "const q = `CREATE MATERIALIZED VIEW m AS SELECT 1`"),
            ],
            Family::SupabaseConfig => vec![
                ("supabase/config.toml", ""),
                ("apps/web/supabase/config.toml", ""),
                ("supabase/config.jsonc", ""),
                ("apps/web/supabase/config.jsonc", ""),
                ("supabase/config.json", ""),
                ("infra/main.tf", "resource \"supabase_settings\" \"s\" {}"),
                ("infra/supabase.hcl", ""),
            ],
            Family::ActionReferences => vec![
                (".github/workflows/ci.yml", ""),
                (".github/workflows/actions.lock", ""),
                (".github/actions/setup/action.yml", ""),
                ("tools/release/action.yaml", ""),
                (".gitea/workflows/ci.yaml", ""),
                (".forgejo/workflows/ci.yaml", ""),
            ],
            // Without Forgejo: it ignores `permissions` in a workflow, so a finding there would ask
            // for a fix that does nothing.
            Family::Workflows => vec![
                (".github/workflows/ci.yml", ""),
                (".gitea/workflows/ci.yaml", ""),
            ],
            Family::CiPipelines => vec![
                (".github/workflows/ci.yml", ""),
                (".github/workflows/actions.lock", ""),
                (".github/actions/setup/action.yml", ""),
                (".gitea/workflows/ci.yaml", ""),
                (".forgejo/workflows/ci.yaml", ""),
                (".gitlab-ci.yml", ""),
                (".gitlab/ci/build.yml", ""),
                ("azure-pipelines.yml", ""),
                ("ci/azure-pipelines-release.yml", ""),
                (".circleci/config.yml", ""),
                ("bitbucket-pipelines.yml", ""),
                (".buildkite/pipeline.yml", ""),
                (".drone.yml", ""),
                (".woodpecker/build.yaml", ""),
                ("Jenkinsfile", "pipeline {}"),
            ],
            Family::ListQueries => vec![
                // Supabase / PostgREST in a Next.js server action.
                (
                    "app/orders/actions.ts",
                    "const { data } = await supabase.from('orders').select('*');",
                ),
                // Prisma in a route handler.
                (
                    "app/api/orders/route.ts",
                    "const rows = await prisma.order.findMany({ where: { userId } });",
                ),
                // Mongoose, Sequelize, TypeORM.
                ("src/routes/users.js", "const users = await User.find({});"),
                ("src/routes/items.js", "const items = await Item.findAll();"),
                (
                    "src/repo/events.ts",
                    "return this.repo.createQueryBuilder('e').getMany();",
                ),
                // Django, SQLAlchemy, Rails, Entity Framework.
                ("orders/views.py", "orders = Order.objects.all()"),
                ("app/api.py", "rows = session.query(Order).all()"),
                ("app/controllers/orders_controller.rb", "@orders = Order.all.order(:id)"),
                ("Controllers/OrdersController.cs", "var rows = await db.Orders.ToListAsync();"),
                // Raw SQL in a Go handler.
                ("internal/http/orders.go", "rows, err := db.Query(\"SELECT id FROM orders\")"),
                // Rails: a bare `Order.all` at the end of a line, and a `where` query.
                ("app/controllers/all_orders_controller.rb", "@orders = Order.all\n"),
                ("app/models/order_scopes.rb", "Order.where(status: 'open')"),
                // Raw SQL with a newline or a tab after SELECT.
                ("internal/db/orders_nl.go", "const q = `SELECT\n id FROM orders`"),
                ("internal/db/orders_tab.go", "const q = `SELECT\tid FROM orders`"),
                // SeaORM, Diesel, Kysely, SQLAlchemy 2.
                (
                    "src/repo/orders.rs",
                    "let rows = order::Entity::find().all(&db).await?;",
                ),
                ("src/repo/diesel_orders.rs", "let rows = orders.load::<Order>(&mut conn)?;"),
                (
                    "src/repo/kysely_orders.ts",
                    "const rows = await db.selectFrom('orders').execute();",
                ),
                (
                    "app/sa2.py",
                    "rows = session.execute(select(Order)).scalars()",
                ),
                // Firestore, Laravel, Entity Framework, Spring Data.
                ("src/feed/firestore.ts", "const snap = await getDocs(collection(db, 'orders'));"),
                (
                    "src/feed/firestore_admin.ts",
                    "const snap = await admin.firestore().collection('orders').get();",
                ),
                ("app/Http/Controllers/OrderController.php", "$orders = Order::all();"),
                ("app/Http/Controllers/OrderGetController.php", "$orders = Order::query()->get();"),
                ("Controllers/ArrayController.cs", "var rows = await db.Orders.ToArrayAsync();"),
                (
                    "src/main/java/OrderService.java",
                    "List<Order> rows = orderRepository.findByStatus(status);",
                ),
                // Django queryset methods other than `all` and `filter`.
                ("orders/exclude_views.py", "rows = Order.objects.exclude(status='x')"),
                ("orders/values_views.py", "rows = Order.objects.values('id')"),
            ],
            Family::ReactEffects => vec![
                ("src/components/Clock.tsx", "useEffect(() => { setInterval(tick, 1000); }, []);"),
                ("app/feed/page.jsx", "React.useEffect(() => { ch.subscribe(); });"),
                ("src/hooks/usePosition.ts", "useLayoutEffect(() => measure(), []);"),
                ("lib/legacy.js", "import { useEffect } from 'react';"),
                // Effect hooks reached through a wrapper name.
                (
                    "src/hooks/useSize.ts",
                    "useIsomorphicLayoutEffect(() => { window.addEventListener('resize', f); }, []);",
                ),
                (
                    "src/hooks/useTick.ts",
                    "useUpdateEffect(() => { setInterval(tick, 1000); }, [n]);",
                ),
                (
                    "src/hooks/useDeep.ts",
                    "useDeepCompareEffect(() => { ch.subscribe(); }, [opts]);",
                ),
            ],
            Family::Terraform => vec![
                ("main.tf", "resource \"aws_s3_bucket\" \"b\" {}"),
                ("infra/modules/db/main.tf", ""),
                ("infra/main.tf.json", "{}"),
                ("envs/prod.tfvars", "env = \"prod\""),
                ("envs/prod.auto.tfvars.json", "{}"),
            ],
            Family::ConcurrentCode => vec![
                ("app/dashboard/page.js", ""),
                ("app/dashboard/page.tsx", ""),
                ("app/api/summary/route.ts", ""),
                ("server/index.mjs", ""),
                ("server/legacy.cjs", ""),
                ("src/App.vue", ""),
                ("src/routes/+page.svelte", ""),
                ("src/pages/index.astro", ""),
                ("app/main.py", ""),
                ("internal/http/overview.go", ""),
                ("Controllers/OverviewController.cs", ""),
                ("Pages/Overview.cshtml", ""),
                ("src/routes/overview.rs", ""),
                ("src/main/java/OverviewController.java", ""),
                ("app/controllers/dashboard_controller.rb", ""),
            ],
            Family::AppAndSchema => vec![
                ("supabase/migrations/0001_orders.sql", ""),
                ("prisma/schema.prisma", ""),
                ("src/db/schema.ts", ""),
                ("app/orders/page.tsx", ""),
                ("server/orders.mjs", ""),
                ("src/routes/orders.js", ""),
                ("src/Orders.vue", ""),
                ("src/routes/orders/+page.svelte", ""),
                ("app/orders.py", ""),
                ("internal/orders/store.go", ""),
                ("app/models/order.rb", ""),
            ],
            Family::Migrations => vec![
                ("supabase/migrations/0002_drop.sql", ""),
                ("prisma/schema.prisma", ""),
                ("src/migrations/1700000000000-DropTotal.ts", ""),
                ("migrations/20240101-drop-total.js", ""),
                ("migrations/20240101-drop-total.cjs", ""),
                ("orders/migrations/0002_drop_total.py", ""),
                ("alembic/versions/3f2a_drop_total.py", ""),
                ("db/migrate/20240101120000_drop_total.rb", ""),
            ],
            Family::CallingCode => vec![
                ("app/api/pay/route.ts", ""),
                ("app/pay/page.tsx", ""),
                ("server/pay.mjs", ""),
                ("server/pay.js", ""),
                ("src/Pay.vue", ""),
                ("src/routes/pay/+page.svelte", ""),
                ("supabase/functions/pay/index.ts", ""),
                ("app/pay.py", ""),
                ("internal/pay/client.go", ""),
                ("app/Services/Pay.php", ""),
            ],
            Family::EventLoopCode => vec![
                ("app/api/report/route.ts", ""),
                ("server/report.js", ""),
                ("server/report.mjs", ""),
                ("server/report.cjs", ""),
                ("supabase/functions/report/index.ts", ""),
                ("Controllers/ReportController.cs", ""),
                ("src/routes/report.rs", ""),
                ("app/report.py", ""),
            ],
            Family::PageAndServer => vec![
                ("app/checkout/page.tsx", ""),
                ("app/checkout/actions.ts", ""),
                ("src/pages/checkout.jsx", ""),
                ("server/checkout.js", ""),
                ("src/Checkout.vue", ""),
                ("src/routes/checkout/+page.svelte", ""),
                ("app/checkout.py", ""),
                ("supabase/migrations/0003_policies.sql", ""),
            ],
            Family::BrowserPages => vec![
                ("src/pages/Orders.jsx", ""),
                ("src/pages/Orders.tsx", ""),
                ("src/hooks/useOrders.js", ""),
                ("src/hooks/useOrders.ts", ""),
                ("public/orders.mjs", ""),
                ("app/orders/actions.ts", ""),
                ("src/Orders.vue", ""),
                ("src/routes/orders/+page.svelte", ""),
                ("src/pages/orders.astro", ""),
            ],
            Family::ReactApp => vec![
                ("src/main.jsx", ""),
                ("src/main.tsx", ""),
                ("src/index.js", ""),
                ("src/router.ts", ""),
                ("app/layout.tsx", ""),
                ("app/global-error.tsx", ""),
                ("app/root.tsx", ""),
                ("pages/_app.js", ""),
            ],
            Family::ServerCode => vec![
                ("app/api/signup/route.ts", ""),
                ("pages/api/signup.jsx", ""),
                ("server/index.mjs", ""),
                ("server/legacy.cjs", ""),
                ("supabase/functions/signup/index.ts", ""),
                ("src/routes/signup/+page.server.js", ""),
                ("src/pages/signup.astro", ""),
                ("app/main.py", ""),
                ("internal/http/signup.go", ""),
                ("src/routes/signup.rs", ""),
                ("src/main/java/SignupController.java", ""),
                ("src/main/kotlin/SignupController.kt", ""),
                ("app/controllers/SignupController.scala", ""),
                ("Controllers/SignupController.cs", ""),
                ("app/Http/Controllers/SignupController.php", ""),
                ("lib/web/signup_controller.ex", ""),
                ("Sources/App/routes.swift", ""),
                (
                    "app/controllers/signups_controller.rb",
                    "class SignupsController < ApplicationController\n  def create\n    WelcomeMailer.welcome.deliver_now\n  end\nend\n",
                ),
                ("app.rb", "require 'sinatra/base'"),
                ("api/signup.rb", "class Signup < Grape::API; end"),
                ("actions/signup.rb", "class Signup < Hanami::Action; end"),
                ("handler.rb", "def lambda_handler(event:, context:)\nend"),
            ],
            Family::AsyncCode => vec![
                (
                    "src/components/SaveButton.tsx",
                    "<button onClick={async () => { await save(form); }} />",
                ),
                ("app/api/orders/route.ts", "export async function POST(req) {}"),
                ("app/actions.ts", "'use server'; export async function createOrder() {}"),
                ("src/hooks/useFeed.js", "useEffect(() => { load().then(setRows); }, []);"),
                ("server/index.mjs", "app.get('/x', async (req, res) => {});"),
            ],
        }
    }

    /// `(path, content)` that must NOT be sent.
    fn must_skip(self) -> (&'static str, &'static str) {
        match self {
            // A component that renders a list it was handed reads nothing itself.
            Family::ListQueries => (
                "src/components/OrderList.tsx",
                "export const OrderList = ({ orders }) => <ul>{orders.map((o) => <li key={o.id}>{o.id}</li>)}</ul>;",
            ),
            // A component with no effect hook cannot hold an effect without cleanup.
            Family::ReactEffects => (
                "src/components/Badge.tsx",
                "export const Badge = ({ n }) => <b>{n}</b>;",
            ),
            // Synchronous code awaits nothing and chains no promise.
            Family::AsyncCode => (
                "src/components/Badge.tsx",
                "export const Badge = ({ n }) => <b>{n}</b>;",
            ),
            // The fix names no way to run calls together in PHP.
            Family::ConcurrentCode => (
                "app/Http/Controllers/DashboardController.php",
                "<?php\nclass DashboardController extends Controller {\n  public function show() {\n    $orders = Order::recent();\n    $news = News::latest();\n  }\n}\n",
            ),
            // Infrastructure files neither ask the database for a column nor hold a check of a page.
            Family::AppAndSchema | Family::PageAndServer => {
                ("infra/main.tf", "resource \"aws_sqs_queue\" \"orders\" {}")
            }
            // A Python server draws no page in the browser.
            Family::BrowserPages | Family::ReactApp => {
                ("app/orders.py", "def orders():\n    return Order.objects.all()\n")
            }
            // A page doesn't change the shape of the database.
            Family::Migrations => (
                "src/components/OrderList.tsx",
                "export const OrderList = ({ orders }) => <ul>{orders.length}</ul>;",
            ),
            // A table definition calls nothing that can fail at run time.
            Family::CallingCode => (
                "supabase/migrations/0001_orders.sql",
                "create table orders (id uuid primary key);",
            ),
            // The Go runtime runs other goroutines while one blocks.
            Family::EventLoopCode => (
                "internal/http/report.go",
                "func report(w http.ResponseWriter, r *http.Request) {\n\ttime.Sleep(5 * time.Second)\n}\n",
            ),
            // A table definition answers nobody.
            Family::ServerCode => (
                "db/migrations/0001_signups.sql",
                "create table signups (id uuid primary key);",
            ),
            _ => (
                "src/lib/format.ts",
                "export const money = (n: number) => n;",
            ),
        }
    }
}

/// Every rule that declares `applies_to`, with its family.
const REVIEWED: &[(&str, Family)] = &[
    ("SUPABASE-RLS-ENABLED-1", Family::SqlStatements),
    ("SUPABASE-RLS-INITPLAN-1", Family::SqlStatements),
    ("SUPABASE-RLS-NO-POLICY-1", Family::SqlStatements),
    ("SUPABASE-RLS-PERMISSIVE-TRUE-1", Family::SqlStatements),
    ("SUPABASE-RLS-USER-METADATA-1", Family::SqlStatements),
    ("SUPABASE-RLS-VIEW-INVOKER-1", Family::SqlStatements),
    ("SUPABASE-EXPOSURE-MATVIEW-1", Family::SqlStatements),
    ("SUPABASE-AUTH-USERS-EXPOSED-1", Family::SqlStatements),
    (
        "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
        Family::SqlStatements,
    ),
    (
        "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1",
        Family::SqlStatements,
    ),
    ("SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1", Family::SqlStatements),
    ("SUPABASE-FUNC-SEARCH-PATH-1", Family::SqlStatements),
    ("SUPABASE-STORAGE-OBJECT-POLICY-1", Family::SqlStatements),
    ("SUPABASE-AUTH-SESSION-LIFETIME-1", Family::SupabaseConfig),
    ("SUPABASE-EXPOSURE-SCHEMAS-1", Family::SupabaseConfig),
    ("CICD-PIN-THIRD-PARTY-ACTIONS-1", Family::ActionReferences),
    ("CICD-LEAST-PRIVILEGE-TOKEN-1", Family::Workflows),
    ("CICD-NO-SECRETS-ON-FORK-PR-1", Family::CiPipelines),
    ("ARCH-BOUNDED-LIST-READS-1", Family::ListQueries),
    ("ARCH-SLOW-WORK-OUT-OF-REQUEST-1", Family::ServerCode),
    ("ARCH-PARALLEL-INDEPENDENT-1", Family::ConcurrentCode),
    ("ARCH-APP-DATABASE-AGREE-1", Family::AppAndSchema),
    ("ARCH-DESTRUCTIVE-MIGRATION-1", Family::Migrations),
    ("ARCH-FAILED-CALL-HANDLED-1", Family::CallingCode),
    ("ARCH-NO-BLOCKING-IN-ASYNC-1", Family::EventLoopCode),
    ("ARCH-SERVER-ENFORCED-RULES-1", Family::PageAndServer),
    ("ARCH-CACHE-REFRESH-1", Family::BrowserPages),
    ("ARCH-LOAD-IN-STEPS-1", Family::BrowserPages),
    ("UI-DOUBLE-SUBMIT-1", Family::BrowserPages),
    ("UI-OPTIMISTIC-UNDO-1", Family::BrowserPages),
    ("UI-STALE-RESPONSE-1", Family::BrowserPages),
    ("UI-ERROR-BOUNDARY-1", Family::ReactApp),
    ("JAVASCRIPT-REACT-EFFECT-CLEANUP-1", Family::ReactEffects),
    ("JAVASCRIPT-ASYNC-REJECTION-HANDLED-1", Family::AsyncCode),
    ("IAC-TERRAFORM-ENCRYPTION-AT-REST-1", Family::Terraform),
    ("IAC-TERRAFORM-DATABASE-EXPOSURE-1", Family::Terraform),
    ("IAC-TERRAFORM-ACCESS-LOGGING-1", Family::Terraform),
    ("IAC-TERRAFORM-DELETION-PROTECTION-1", Family::Terraform),
    ("IAC-TERRAFORM-WILDCARD-IAM-POLICY-1", Family::Terraform),
    ("IAC-TERRAFORM-PUBLIC-BUCKET-1", Family::Terraform),
    ("IAC-TERRAFORM-REMOTE-STATE-1", Family::Terraform),
    ("IAC-TERRAFORM-NETWORK-EXPOSURE-1", Family::Terraform),
];

async fn corpus() -> camerata_rules::RuleSet {
    let (set, errors) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(
        errors.is_empty(),
        "the corpus must load cleanly, so no applies_to value is invalid: {errors:?}"
    );
    set
}

#[tokio::test]
async fn the_scoped_rules_are_exactly_the_reviewed_set() {
    let set = corpus().await;
    let mut declared: Vec<String> = set
        .iter()
        .filter(|r| r.applies_to.is_some())
        .map(|r| r.id.0.clone())
        .collect();
    declared.sort();
    let mut reviewed: Vec<String> = REVIEWED.iter().map(|(id, _)| (*id).to_string()).collect();
    reviewed.sort();
    assert_eq!(
        declared, reviewed,
        "a rule gained or lost `applies_to`: review its recall risk, then update REVIEWED \
         (and the report's list of scoped rules)"
    );
}

#[tokio::test]
async fn every_scoped_rule_is_still_sent_every_surface_its_text_reads_and_not_unrelated_code() {
    let set = corpus().await;
    for (id, family) in REVIEWED {
        let rule = audit_rules(&[((*id).to_string(), "d".to_string())], Some(&set))
            .pop()
            .unwrap();
        assert!(
            rule.applies_to.is_some(),
            "{id} must carry its declared scope"
        );
        for (path, content) in family.must_send() {
            let files = vec![((*path).to_string(), (*content).to_string())];
            assert_eq!(
                files_for_rule(&rule, true, &files).len(),
                1,
                "{id}: must be sent {path} (recall)"
            );
        }
        let (skip_path, skip_content) = family.must_skip();
        let skip = vec![(skip_path.to_string(), skip_content.to_string())];
        assert!(
            files_for_rule(&rule, true, &skip).is_empty(),
            "{id}: must not be sent {skip_path} (the saving)"
        );
        // Switch off: the same rule is sent everything.
        assert_eq!(files_for_rule(&rule, false, &skip).len(), 1, "{id}");
    }
}

#[tokio::test]
async fn a_declared_scope_never_contradicts_the_rules_own_id_prefix_language() {
    // A `RUST-` rule scoped to only Python paths would match nothing: refuse that shape.
    let set = corpus().await;
    for rule in set.iter() {
        let Some(applies) = &rule.applies_to else {
            continue;
        };
        let by_id = camerata_server::scan_routing::rule_scope(&rule.id.0);
        if let camerata_server::scan_routing::Scope::Language(prefix) = by_id {
            assert!(
                applies.languages.is_empty() || applies.languages.iter().any(|l| l == prefix),
                "{}: id-prefix language {prefix} is not in its declared languages",
                rule.id.0
            );
        }
    }
}

#[tokio::test]
async fn no_scoped_rule_is_an_absence_rule_whose_finding_is_that_a_file_kind_is_missing() {
    // A rule scoped to workflow files gets zero files in a repo with none; it is then reported
    // not-assessed instead of reaching a finding about the absence. So no scoped rule may be one
    // whose conformance is "a scan, scanner or check EXISTS".
    const ABSENCE_RULES: &[&str] = &[
        "CICD-CODEQL-SECURITY-SCAN-1",
        "CICD-SEMGREP-SECURITY-SCAN-1",
        "CICD-DEPENDENCY-AUDIT-1",
        "CICD-PRIVILEGED-DEPLOY-GATE-1",
        "CICD-BUILD-PROVENANCE-1",
        "SUPABASE-AUTH-PASSWORD-POLICY-1",
        "SUPABASE-AUTH-EMAIL-CONFIRMATION-1",
    ];
    let set = corpus().await;
    for id in ABSENCE_RULES {
        let rule = set
            .get_by_id(id)
            .unwrap_or_else(|| panic!("{id} missing from corpus"));
        assert!(
            rule.applies_to.is_none(),
            "{id} reasons from what is absent; scoping it would turn a missing-file finding into a \
             not-assessed row"
        );
    }
}

/// A Laravel or Ktor app nearly always has a JavaScript file, which is enough to suggest the
/// parallel rule. It is then sent that file and never the server code, because the rule's fix
/// names no way to run calls together in that language (#1642, second review). Ruby and Java are
/// named in the fix, so their server code is sent.
#[tokio::test]
async fn beside_a_script_the_parallel_rule_reads_only_the_languages_its_fix_names() {
    let set = corpus().await;
    let texts = set.get_by_id("ARCH-PARALLEL-INDEPENDENT-1").unwrap();
    for option in &texts.options {
        let fix = option.remediation.as_deref().unwrap();
        for (language, named) in [
            ("in Java", true),
            ("in Ruby", true),
            ("PHP", false),
            ("Kotlin", false),
        ] {
            assert_eq!(fix.contains(language), named, "{}: {language}", option.id);
        }
    }
    let rule = audit_rules(
        &[("ARCH-PARALLEL-INDEPENDENT-1".to_string(), "d".to_string())],
        Some(&set),
    )
    .pop()
    .unwrap();
    for (script, server, named) in [
        (
            "app/javascript/application.js",
            "app/controllers/dashboard_controller.rb",
            true,
        ),
        (
            "frontend/src/main.ts",
            "src/main/java/DashboardController.java",
            true,
        ),
        (
            "resources/js/app.js",
            "app/Http/Controllers/DashboardController.php",
            false,
        ),
        (
            "frontend/src/main.ts",
            "src/main/kotlin/DashboardController.kt",
            false,
        ),
    ] {
        let files: Vec<(String, String)> = [script, server, "Gemfile", "composer.json", "pom.xml"]
            .iter()
            .map(|p| ((*p).to_string(), "x\n".to_string()))
            .collect();
        let sent: Vec<String> = files_for_rule(&rule, true, &files)
            .iter()
            .map(|(p, _)| p.clone())
            .collect();
        let expected: Vec<&str> = if named {
            vec![script, server]
        } else {
            vec![script]
        };
        assert_eq!(sent, expected, "{server}");
    }
}
