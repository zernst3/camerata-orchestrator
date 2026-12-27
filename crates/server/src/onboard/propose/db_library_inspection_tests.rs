//! #1735, through the product's own path: a folder on disk, the files an inspection reads from it
//! (`read_local_repo_files`), the rules it proposes and a whole inspection with them. The reviewer
//! is a scripted stand-in: it plays planted answers and keeps what it was handed. No model is
//! called, so how well a real one judges a schema is not proven here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::db_libraries::all_labels;
use super::db_library_tests::SCHEMA;
use super::*;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{
    AgentRun, FinderChoice, FollowUp, PieceAgent, PieceLimits, Room, ScriptStep, ScriptedAgent,
};
use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::onboard::files::read_local_repo_files;
use crate::onboard::scope::{RepoScope, ScanScope};
use crate::onboard::{ScanReport, SelectedRule};

const REPO: &str = "acme/shop";
const DECIMALS: &str = "ARCH-EXACT-DECIMALS-1";
const ZONE: &str = "SQL-TIMESTAMPTZ-1";
const CLOSED_SET: &str = "SQL-ENUM-TEXT-CONSTRAINT-1";
const CASCADE: &str = "SQL-FK-CASCADE-FINANCIAL-1";
const PARTIAL_INDEX: &str = "SQL-SOFT-DELETE-PARTIAL-INDEX-1";
const RECORD: &str = "SQL-PRIVILEGED-WRITE-AUDIT-1";
const INDEX: &str = "SQL-DB-INDEX-1";

const PAGE: (&str, &str) = ("src/index.ts", "export const ok = true;\n");

/// A made-up app in a folder of its own.
fn app(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temp dir");
    for (path, text) in files {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, text).expect("the file");
    }
    dir
}

/// The stack an inspection sees: only from the files it reads.
fn stack_on_disk(dir: &tempfile::TempDir) -> RepoStack {
    let read = read_local_repo_files(dir.path(), &RepoScope::default()).expect("the files");
    detect_stack(REPO, &read.files)
}

fn libraries(s: &RepoStack) -> Vec<&str> {
    let known = all_labels();
    let frameworks = s.frameworks.iter().map(String::as_str);
    frameworks.filter(|f| known.contains(f)).collect()
}

/// A planted fault: the rule, the file and the line of code, without its indent.
type Fault = (&'static str, &'static str, &'static str);

/// Reads every file it is given, reports the planted faults whose rule it was asked and calls
/// every other rule clean.
struct Reviewer {
    faults: Vec<Fault>,
    seen: Arc<Mutex<Seen>>,
}

/// What the reviewer was handed.
#[derive(Default)]
struct Seen {
    /// Rule id to the part of the checklist about it.
    checklist: BTreeMap<String, String>,
    files: BTreeMap<String, String>,
}

/// Text that the room serves with a line number in front of each line, without the numbers.
fn unnumbered(text: &str) -> String {
    let lines = text.lines();
    lines
        .map(|l| l.split_once('\t').map_or(l, |(_, text)| text).to_string() + "\n")
        .collect()
}

impl Reviewer {
    fn script(&self, room: &Room) -> Vec<ScriptStep> {
        let out = |file: &str, value: serde_json::Value| ScriptStep::Write {
            path: format!("_camerata/out/{file}"),
            text: value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_string),
        };
        if !room.extra_files().is_empty() {
            return vec![
                out("problems-1.json", json!([])),
                out("leads-answers.json", json!([])),
            ];
        }
        let mut seen = self.seen.lock().unwrap();
        let read = room.read_plain("_camerata/checklist.md", 1, usize::MAX);
        let checklist = unnumbered(&read.expect("the checklist").text);
        for part in checklist.split("\n## ").skip(1) {
            if let Some((rule, _)) = part.split_once(": ") {
                seen.checklist.insert(rule.to_string(), part.to_string());
            }
        }
        let mut steps = Vec::new();
        for (path, count) in room.piece_line_counts() {
            let text = room.piece_file_text(&path).expect("a file of the piece");
            seen.files.insert(path.clone(), unnumbered(&text));
            steps.push(ScriptStep::Read {
                path,
                first_line: 1,
                count,
            });
        }
        let (mut problems, mut citations) = (Vec::new(), Vec::new());
        for (rule, path, code) in &self.faults {
            let text = seen.files.get(*path);
            let line = text.and_then(|t| t.lines().position(|l| l.trim() == *code));
            let (Some(line), true) = (line, seen.checklist.contains_key(*rule)) else {
                continue;
            };
            let n = problems.len() + 1;
            problems.push(json!({
                "n": n, "path": path, "line": line + 1, "end_line": line + 1,
                "severity": "high", "title": format!("The line `{code}` needs a change"),
                "code": code, "what": format!("The schema says `{code}`."),
                "why": "The app stores a wrong value.", "fix": "Change the column.",
                "sure": "yes", "effort": "low", "label": format!("planted {n}")
            }));
            citations.push(json!({"n": n, "rule": rule}));
        }
        let first = room.piece_files().first().cloned().unwrap_or_default();
        let answers: Vec<_> = seen
            .checklist
            .keys()
            .map(|rule| {
                let of_rule = citations.iter().filter(|c| c["rule"] == rule.as_str());
                let numbers: Vec<_> = of_rule.map(|c| c["n"].clone()).collect();
                if numbers.is_empty() {
                    json!({"rule": rule, "answer": "clean", "places": [{"path": first, "line": 1}]})
                } else {
                    json!({"rule": rule, "answer": "problems", "problems": numbers})
                }
            })
            .collect();
        steps.push(out("problems-1.json", json!(problems)));
        steps.push(out(
            "checklist.json",
            json!({"citations": citations, "answers": answers}),
        ));
        steps.push(out(
            "card.md",
            json!("Entry points: none. It trusts its callers."),
        ));
        steps.push(out("unread.json", json!([])));
        steps
    }
}

#[async_trait::async_trait]
impl PieceAgent for Reviewer {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let steps = self.script(room);
        ScriptedAgent::new(steps).run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        _room: &Room,
        _prior: &AgentRun,
        turn: &FollowUp,
        _limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        anyhow::bail!("the review was complete, and still: {}", turn.message)
    }
}

/// The stages around the finder have no model.
struct NoModel;

#[async_trait::async_trait]
impl LlmPort for NoModel {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        crate::rule_fit::judge::stand_in_response(&req)
            .ok_or_else(|| anyhow::anyhow!("no model in this test"))
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The rules checked by default for the app, as the first look at a new project offers them.
async fn offered(dir: &tempfile::TempDir) -> Vec<SelectedRule> {
    let report = crate::onboard::scan_repos_parked(
        &[(REPO.to_string(), dir.path().to_path_buf())],
        Vec::new(),
        &ScanScope::none(),
        LanguageParking::none(),
    )
    .await;
    let rules = report.proposed_rules.into_iter();
    rules
        .filter(|r| r.is_auto_recommended)
        .map(|r| {
            let chosen = r
                .options
                .iter()
                .find(|o| Some(&o.id) == r.default_option.as_ref());
            SelectedRule {
                directive: chosen.map(|o| o.directive.clone()).unwrap_or_default(),
                id: r.id,
                repos: vec![REPO.to_string()],
            }
        })
        .collect()
}

/// A whole inspection of the app with `rules`. The caller holds the environment guard.
async fn inspect(
    dir: &tempfile::TempDir,
    rules: &[SelectedRule],
    faults: Vec<Fault>,
) -> (ScanReport, Seen) {
    let (library, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    let seen = Arc::new(Mutex::new(Seen::default()));
    let reviewer = Arc::new(Reviewer {
        faults,
        seen: seen.clone(),
    });
    let controls = crate::cost_cap::RunControls {
        finder: FinderChoice::Agent,
        ..Default::default()
    };
    let (report, _) = with_agent_override(
        reviewer,
        crate::onboard::audit_repos_with_llm_controlled(
            &NoModel,
            &[(REPO.to_string(), dir.path().to_path_buf())],
            rules,
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            false,
            true, // the review
            true, // the checks without a model
            crate::llm::BackendResolution::Api,
            Some(&library),
            &HashMap::new(),
            controls,
        ),
    )
    .await;
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    (report, seen)
}

/// No download of the dependency audit tool.
fn no_downloads() -> camerata_test_env::EnvGuard {
    camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1")
}

fn assert_found_once(report: &ScanReport, dir: &tempfile::TempDir, (rule, path, code): Fault) {
    let rows: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.rule_id == rule && f.path == path)
        .collect();
    assert_eq!(rows.len(), 1, "{rule} in {path}: {:?}", report.findings);
    let text = std::fs::read_to_string(dir.path().join(path)).expect("the file");
    let line = text.lines().nth(rows[0].line - 1).map(str::trim);
    assert_eq!(line, Some(code), "{rule}");
}

// ── Must-fix 5: an inspection reads `.prisma` files ─────────────────────────────────────────

const PRISMA_TOOL: &str = r#"{"name":"shop","devDependencies":{"prisma":"7.10.1"}}"#;
const PRISMA_CLIENT: &str = r#"{"name":"shop","dependencies":{"@prisma/client":"7.10.1"}}"#;

/// A Prisma schema, no SQL file and no import of the package (Prisma 7 generates its client into
/// the app).
#[test]
fn a_prisma_schema_alone_is_read_and_sets_prisma() {
    let dir = app(&[
        ("package.json", PRISMA_TOOL),
        ("prisma/schema.prisma", SCHEMA),
        PAGE,
    ]);
    assert_eq!(libraries(&stack_on_disk(&dir)), ["Prisma"]);
}

/// A schema that names MongoDB holds documents, also when the package file names the client. A
/// provider in a comment decides nothing, and a schema with tables beside it brings both.
#[test]
fn a_prisma_schema_on_mongodb_is_read_and_sets_the_label_without_tables() {
    let mongo = SCHEMA.replace("\"postgresql\"", "\"mongodb\"");
    let commented = SCHEMA.replace(
        "provider = \"postgresql\"",
        "// provider = \"mongodb\"\n  /* provider = \"mongodb\" */\n  provider = \"postgresql\"",
    );
    for (schemas, labels) in [
        (
            vec![("prisma/schema.prisma", mongo.as_str())],
            vec!["Prisma on MongoDB"],
        ),
        (
            vec![("prisma/schema.prisma", commented.as_str())],
            vec!["Prisma"],
        ),
        (
            vec![
                ("apps/a/schema.prisma", mongo.as_str()),
                ("apps/b/schema.prisma", SCHEMA),
            ],
            vec!["Prisma", "Prisma on MongoDB"],
        ),
    ] {
        let mut files = vec![("package.json", PRISMA_CLIENT)];
        files.extend(schemas);
        assert_eq!(libraries(&stack_on_disk(&app(&files))), labels);
    }
}

/// `.prisma` is counted and searched for secrets like every file that is read, and no longer
/// listed as a type that isn't.
#[test]
fn a_prisma_schema_is_counted_and_not_listed_as_unread() {
    let without = app(&[("package.json", PRISMA_TOOL), PAGE]);
    let with = app(&[
        ("package.json", PRISMA_TOOL),
        PAGE,
        ("prisma/schema.prisma", SCHEMA),
    ]);
    let count = |dir: &tempfile::TempDir| {
        crate::onboard::count::count_repo(dir.path(), &RepoScope::default()).expect("the count")
    };
    let (without, with) = (count(&without), count(&with));
    assert_eq!(with.total_files, without.total_files + 1);
    assert_eq!(
        with.total_lines,
        without.total_lines + SCHEMA.lines().filter(|l| !l.is_empty()).count()
    );
    assert!(
        !with
            .not_read
            .iter()
            .any(|g| g.files.iter().any(|f| f.path.ends_with(".prisma"))),
        "{:?}",
        with.not_read
    );
}

/// A token in a schema is found without a model.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_secret_in_a_prisma_schema_is_found() {
    const PATH: &str = "prisma/schema.prisma";
    let _env = no_downloads();
    // Put together here, so no file of this repository holds the shape of a token.
    let token = format!("ghp_{}", "0123456789".repeat(4));
    let schema = SCHEMA.replace(
        "provider = \"postgresql\"",
        &format!("provider = \"postgresql\"\n  // the token of the build: {token}"),
    );
    let dir = app(&[("package.json", PRISMA_TOOL), (PATH, &schema), PAGE]);
    let (report, _) = inspect(&dir, &[], Vec::new()).await;
    let found = report.findings.iter().filter(|f| f.path == PATH);
    let rules: Vec<&str> = found.map(|f| f.rule_id.as_str()).collect();
    assert!(
        rules.contains(&"SEC-NO-HARDCODED-SECRETS-1"),
        "{:?}",
        report.findings
    );
}

// ── Must-fix 1: the Prisma of today ─────────────────────────────────────────────────────────

/// A schema of Prisma 8 starts with a mark and has no `datasource`: the package names the
/// database. With no package in sight, models alone still are a database.
#[test]
fn a_schema_of_prisma_8_sets_the_label_of_its_package() {
    const CONTRACT: &str = "// use prisma-8\n\nmodel Item {\n  id    Int   @id\n  price Float\n}\n";
    for (package, label) in [
        ("prisma", "Prisma"),
        ("@prisma/orm-sqlite", "Prisma"),
        ("@prisma/orm-mongo", "Prisma on MongoDB"),
    ] {
        let manifest = format!(r#"{{"dependencies":{{"{package}":"8.0.1"}}}}"#);
        let dir = app(&[
            ("package.json", &manifest),
            ("src/prisma/contract.prisma", CONTRACT),
        ]);
        assert_eq!(libraries(&stack_on_disk(&dir)), [label], "{package}");
    }
}

/// Prisma 7 may split a schema: the models in one file say nothing against the `datasource` in
/// the other.
#[test]
fn the_parts_of_a_split_schema_are_one_schema() {
    let dir = app(&[
        ("package.json", PRISMA_TOOL),
        (
            "prisma/main.prisma",
            "datasource db {\n  provider = \"mongodb\"\n}\n",
        ),
        (
            "prisma/models/item.prisma",
            "model Item {\n  id String @id @map(\"_id\")\n}\n",
        ),
    ]);
    assert_eq!(libraries(&stack_on_disk(&dir)), ["Prisma on MongoDB"]);
}

/// The word alone is no schema.
#[test]
fn a_prisma_file_without_a_model_or_a_datasource_brings_nothing() {
    let dir = app(&[
        ("package.json", PRISMA_TOOL),
        (
            "prisma/notes.prisma",
            "// model Item {\n/* datasource db {\n   model Item {\n} */\nenum Size {\n  S\n}\n",
        ),
    ]);
    assert!(libraries(&stack_on_disk(&dir)).is_empty());
}

// ── Whole inspections ───────────────────────────────────────────────────────────────────────

const PRISMA_SCHEMA: &str = "datasource db {
  provider = \"postgresql\"
}

model Invoice {
  id        Int       @id @default(autoincrement())
  price     Float
  startedAt DateTime  @db.Timestamp(3)
  status    String
  cart      Cart      @relation(fields: [cartId], references: [id], onDelete: Cascade)
  cartId    Int
}

model Cart {
  id       Int       @id @default(autoincrement())
  invoices Invoice[]
}
";

const DRIZZLE_SCHEMA: &str =
    "import { integer, pgTable, real, serial, text, timestamp } from 'drizzle-orm/pg-core';

export const carts = pgTable('carts', { id: serial('id').primaryKey() });

export const invoices = pgTable('invoices', {
  id: serial('id').primaryKey(),
  price: real('price').notNull(),
  startedAt: timestamp('started_at', { mode: 'string' }).notNull(),
  status: text('status').notNull(),
  cartId: integer('cart_id').references(() => carts.id, { onDelete: 'cascade' }),
});
";

const MONGOOSE_MODEL: &str = "import mongoose from 'mongoose';

const invoice = new mongoose.Schema({
  // For example 19.99.
  price: { type: Number, required: true },
  status: String,
});
export const Invoice = mongoose.model('Invoice', invoice);
";

/// The smoke test of #1735: an app with a Prisma schema with `price Float` and no SQL file gets
/// the database rules without a further choice, the schema reaches the reviewer whole, and the
/// finding names the column.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_prisma_app_is_asked_the_database_rules_and_its_float_price_is_a_finding() {
    const PATH: &str = "prisma/schema.prisma";
    let _env = no_downloads();
    let dir = app(&[("package.json", PRISMA_TOOL), (PATH, PRISMA_SCHEMA), PAGE]);
    let faults: Vec<Fault> = vec![
        (DECIMALS, PATH, "price     Float"),
        (CLOSED_SET, PATH, "status    String"),
        (
            CASCADE,
            PATH,
            "cart      Cart      @relation(fields: [cartId], references: [id], onDelete: Cascade)",
        ),
    ];
    let (report, seen) = inspect(&dir, &offered(&dir).await, faults.clone()).await;
    for rule in [
        DECIMALS,
        ZONE,
        CLOSED_SET,
        CASCADE,
        INDEX,
        PARTIAL_INDEX,
        RECORD,
    ] {
        assert!(seen.checklist.contains_key(rule), "{rule} was asked");
    }
    assert_eq!(
        seen.files.get(PATH).map(String::as_str),
        Some(PRISMA_SCHEMA)
    );
    for fault in faults {
        assert_found_once(&report, &dir, fault);
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_drizzle_app_is_asked_the_database_rules() {
    const PATH: &str = "src/db/schema.ts";
    let _env = no_downloads();
    let dir = app(&[
        (
            "package.json",
            r#"{"name":"shop","dependencies":{"drizzle-orm":"0.45.4"}}"#,
        ),
        (PATH, DRIZZLE_SCHEMA),
        PAGE,
    ]);
    let faults: Vec<Fault> = vec![
        (DECIMALS, PATH, "price: real('price').notNull(),"),
        (
            ZONE,
            PATH,
            "startedAt: timestamp('started_at', { mode: 'string' }).notNull(),",
        ),
        (CLOSED_SET, PATH, "status: text('status').notNull(),"),
        (
            CASCADE,
            PATH,
            "cartId: integer('cart_id').references(() => carts.id, { onDelete: 'cascade' }),",
        ),
    ];
    let (report, seen) = inspect(&dir, &offered(&dir).await, faults.clone()).await;
    for rule in [
        DECIMALS,
        ZONE,
        CLOSED_SET,
        CASCADE,
        INDEX,
        PARTIAL_INDEX,
        RECORD,
    ] {
        assert!(seen.checklist.contains_key(rule), "{rule} was asked");
    }
    for fault in faults {
        assert_found_once(&report, &dir, fault);
    }
}

/// Documents: exact values and the record of privileged writes, and nothing about tables.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_mongodb_app_is_asked_the_rules_that_make_sense_without_tables() {
    const PATH: &str = "src/invoice.ts";
    let _env = no_downloads();
    let dir = app(&[
        (
            "package.json",
            r#"{"name":"shop","dependencies":{"mongoose":"9.13.6"}}"#,
        ),
        (PATH, MONGOOSE_MODEL),
        PAGE,
    ]);
    let fault = (DECIMALS, PATH, "price: { type: Number, required: true },");
    let (report, seen) = inspect(&dir, &offered(&dir).await, vec![fault]).await;
    for rule in [DECIMALS, RECORD] {
        assert!(seen.checklist.contains_key(rule), "{rule} was asked");
    }
    for rule in [ZONE, CLOSED_SET, CASCADE, INDEX, PARTIAL_INDEX] {
        assert!(!seen.checklist.contains_key(rule), "{rule} is about tables");
    }
    assert_found_once(&report, &dir, fault);
}

/// The twin: a tool of the developers, a keyword, a comment, a text and a made-up app of the
/// tests name libraries, and the app uses none.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_app_that_only_names_a_library_is_asked_no_database_rule() {
    let _env = no_downloads();
    let dir = app(&[
        (
            "package.json",
            r#"{"name":"shop","keywords":["prisma","mongodb"],"dependencies":{"zod":"4.0.0"},"devDependencies":{"drizzle-orm":"0.45.4","pg":"8.23.1"}}"#,
        ),
        (
            "src/index.ts",
            "// import { Pool } from 'pg';\nexport const tip = \"npm install mongoose\";\n",
        ),
        (
            "tests/fixtures/shop/package.json",
            r#"{"dependencies":{"pg":"8.23.1"}}"#,
        ),
        ("tests/fixtures/shop/schema.prisma", PRISMA_SCHEMA),
    ]);
    let (_, seen) = inspect(&dir, &offered(&dir).await, Vec::new()).await;
    assert!(
        seen.checklist.contains_key(DECIMALS),
        "a review took place: {:?}",
        seen.checklist.keys()
    );
    for rule in [ZONE, CLOSED_SET, CASCADE, INDEX, PARTIAL_INDEX, RECORD] {
        assert!(!seen.checklist.contains_key(rule), "{rule}");
    }
}

// ── Must-fix 4: correct code on MySQL and SQLite ────────────────────────────────────────────

/// Correct tables on MySQL and on SQLite, with every database rule on. The reviewer is handed the
/// words that call these columns correct, and nothing without a model reports them.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn correct_tables_on_mysql_and_sqlite_have_no_finding_and_the_rules_say_why() {
    const PATH: &str = "src/db/schema.ts";
    const MYSQL: &str =
        "import { decimal, int, mysqlEnum, mysqlTable, timestamp } from 'drizzle-orm/mysql-core';

export const invoices = mysqlTable('invoices', {
  id: int('id').autoincrement().primaryKey(),
  price: decimal('price', { precision: 12, scale: 2 }).notNull(),
  status: mysqlEnum('status', ['open', 'paid']).notNull(),
  createdAt: timestamp('created_at').defaultNow().notNull(),
  updatedAt: timestamp('updated_at').defaultNow().onUpdateNow().notNull(),
});
";
    const SQLITE: &str =
        "import { check, integer, sqliteTable, text } from 'drizzle-orm/sqlite-core';
import { sql } from 'drizzle-orm';

export const invoices = sqliteTable('invoices', {
  id: integer('id').primaryKey({ autoIncrement: true }),
  priceInCents: integer('price_in_cents').notNull(),
  status: text('status', { enum: ['open', 'paid'] }).notNull(),
  createdAt: integer('created_at', { mode: 'timestamp' }).notNull(),
  updatedAt: integer('updated_at', { mode: 'timestamp' }).notNull(),
}, (t) => [check('status_known', sql`${t.status} in ('open', 'paid')`)]);
";
    let _env = no_downloads();
    for (driver, schema) in [("mysql2", MYSQL), ("better-sqlite3", SQLITE)] {
        let manifest =
            format!(r#"{{"dependencies":{{"drizzle-orm":"0.45.4","{driver}":"1.0.0"}}}}"#);
        let dir = app(&[("package.json", &manifest), (PATH, schema), PAGE]);
        let rules = offered(&dir).await;
        let (report, seen) = inspect(&dir, &rules, Vec::new()).await;

        let database_rules: Vec<&str> = rules
            .iter()
            .map(|r| r.id.as_str())
            .filter(|id| id.starts_with("SQL-"))
            .collect();
        assert!(database_rules.contains(&ZONE), "{database_rules:?}");
        for rule in database_rules {
            assert!(seen.checklist.contains_key(rule), "{driver}: {rule}");
        }
        for (rule, words) in [
            (
                ZONE,
                "MySQL's and MariaDB's `TIMESTAMP`, which is stored as UTC",
            ),
            (
                ZONE,
                "such as SQLite or MySQL's `DATETIME`, when the code writes UTC",
            ),
            (PARTIAL_INDEX, "such as a generated column in MySQL"),
        ] {
            let asked = &seen.checklist[rule];
            assert!(asked.contains(words), "{driver}: {rule}: {asked}");
        }
        let on_schema: Vec<_> = report.findings.iter().filter(|f| f.path == PATH).collect();
        assert!(on_schema.is_empty(), "{driver}: {on_schema:?}");
    }
}

// ── Must-fix 3: projects saved before ───────────────────────────────────────────────────────

fn chosen(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(ToString::to_string).collect()
}

/// A project saved before keeps its choices, and one line names the rules it doesn't have. Who
/// chose one of them was offered them all, so what is left out was left out on purpose.
#[tokio::test]
async fn a_saved_project_without_the_new_rules_gets_a_line_and_one_that_left_a_rule_out_none() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let line = |files: &[(&str, &str)], saved: &BTreeSet<String>| {
        newly_offered_database_rules(&stack_on_disk(&app(files)), saved, &library)
    };
    let prisma = [("package.json", PRISMA_CLIENT), PAGE];
    let before = chosen(&[DECIMALS, "SQL-DB-NPLUSONE-1", "ARCH-DEAD-CODE-1"]);

    let note = line(&prisma, &before).expect("a line");
    assert!(
        note.starts_with("acme/shop: this app uses Prisma, and "),
        "{note}"
    );
    for id in [ZONE, INDEX, CASCADE, RECORD] {
        assert!(note.contains(id), "{id}: {note}");
    }
    assert!(!note.contains(DECIMALS), "it had this one before: {note}");
    assert!(
        note.contains("The saved choices of the project are unchanged."),
        "{note}"
    );

    // One rule was left out on purpose.
    let mut all_but_one: BTreeSet<String> = offered(&app(&prisma))
        .await
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert!(all_but_one.remove("SQL-AUDIT-COLUMNS-1"));
    assert_eq!(line(&prisma, &all_but_one), None);

    // No library, or the same rules through SQL files: nothing is new.
    assert_eq!(line(&[PAGE], &before), None);
    let with_sql = [
        ("package.json", PRISMA_CLIENT),
        ("db/schema.sql", "create table t (id int);\n"),
    ];
    assert_eq!(line(&with_sql, &before), None);

    // Documents bring one rule.
    let mongo = [
        ("package.json", r#"{"dependencies":{"mongodb":"8.0.0"}}"#),
        PAGE,
    ];
    let note = line(&mongo, &before).expect("a line");
    assert!(
        note.contains(
            "1 database rule for it is not part of this inspection: SQL-PRIVILEGED-WRITE-AUDIT-1."
        ),
        "{note}"
    );
}

/// The same line through a whole inspection, and the choices stay as they were: no rule is added.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_of_a_saved_project_names_the_rules_and_asks_none_of_them() {
    let _env = no_downloads();
    let dir = app(&[
        ("package.json", PRISMA_TOOL),
        ("prisma/schema.prisma", SCHEMA),
        PAGE,
    ]);
    let mut saved = offered(&dir).await;
    saved.retain(|r| r.id == DECIMALS);
    let (report, seen) = inspect(&dir, &saved, Vec::new()).await;
    let message = report.message.unwrap_or_default();
    assert!(
        message.contains("acme/shop: this app uses Prisma, and ") && message.contains(ZONE),
        "{message}"
    );
    assert_eq!(seen.checklist.keys().collect::<Vec<_>>(), [DECIMALS]);
}
