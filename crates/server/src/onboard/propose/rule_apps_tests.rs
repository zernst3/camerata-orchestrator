//! For every active rule about TypeScript, JavaScript, Python, SQL, Supabase, Firebase, AI, pages,
//! CI and infrastructure: the smallest app its `qualifies` text describes, and that an inspection of
//! this app hands the rule the file its fault would stand in. That takes three things: the file is
//! read at all, the app is offered the rule, and the routing sends the file to it.
//!
//! What an app of the described kind still doesn't get stands in [`GAPS`], each with the reason.

use std::collections::BTreeSet;

use super::{detect_stack, domains_for_stack, propose_rules_from_library};
use crate::scan_routing::{files_for_rule, AuditRule};

/// The files of an app. The fault of its rules would stand in the first one.
type App = &'static [(&'static str, &'static str)];

/// An app and its rules: an id, or `@` and a group for every rule whose own group it is.
type Row = (App, &'static [&'static str]);

/// Some rules name words in their scope, so the code of a server and of a page holds a few lines.
const JS_CODE: &str = "app.get(\"/orders\", async (req, res) => res.json(await db.find()));\n";
const PYTHON_CODE: &str = "def orders():\n    return Order.objects.all()\n";
const PAGE_CODE: &str = "useEffect(() => { load().then(setBoats); }, []);\n";

const JS: App = &[("src/server.js", JS_CODE), ("package.json", "{}")];
const MJS: App = &[("server.mjs", JS_CODE), ("package.json", "{}")];
const TS: App = &[("src/server.ts", JS_CODE), ("package.json", "{}")];
const PYTHON: App = &[("app/main.py", PYTHON_CODE), ("requirements.txt", "")];
const JS_TEST: App = &[("src/price.test.js", ""), ("package.json", "{}")];
const PYTHON_TEST: App = &[("tests/test_price.py", ""), ("requirements.txt", "")];
const SQL: App = &[("db/migrations/0001_first.sql", "")];

const REACT: &str = r#"{"dependencies":{"react":"19.0.0"}}"#;
const VUE: &str = r#"{"dependencies":{"vue":"3.5.0"}}"#;
const NUXT: &str = r#"{"dependencies":{"nuxt":"4.0.0"}}"#;
const SVELTE: &str = r#"{"devDependencies":{"svelte":"5.0.0"}}"#;
const ANGULAR: &str = r#"{"dependencies":{"@angular/core":"21.0.0"}}"#;
const NEXT: &str = r#"{"dependencies":{"next":"16.0.0","react":"19.0.0"}}"#;
const SUPABASE_JS: &str = r#"{"dependencies":{"@supabase/supabase-js":"2.50.0"}}"#;
const FIREBASE_JS: &str = r#"{"dependencies":{"firebase":"12.0.0"}}"#;

/// The rules of the group `ui` that read any page, whatever the framework.
const PAGE_RULES: &[&str] = &["@ui"];

const ROWS: &[Row] = &[
    // ── A server in JavaScript, TypeScript or Python alone ──
    (
        JS,
        &["@api-layer", "@permissions", "@fullstack", "@javascript"],
    ),
    (
        MJS,
        &["@api-layer", "@permissions", "@fullstack", "@javascript"],
    ),
    (
        TS,
        &[
            "@api-layer",
            "@permissions",
            "@fullstack",
            "@javascript",
            "@javascript:typescript",
        ],
    ),
    (
        PYTHON,
        &["@api-layer", "@permissions", "@fullstack", "@python"],
    ),
    (JS, &["@universal"]),
    (PYTHON, &["@universal"]),
    (SQL, &["@universal"]),
    (JS_TEST, &["@testing", "@javascript:testing"]),
    (
        PYTHON_TEST,
        &[
            "@testing",
            "@python:testing",
            "JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1",
        ],
    ),
    // A package's examples and the command that runs the tests.
    (
        &[
            ("README.md", ""),
            ("package.json", "{}"),
            ("src/index.js", ""),
        ],
        &["TESTING-DOC-EXAMPLES-RUN-1"],
    ),
    (
        &[("Makefile", ""), ("tests/test_price.py", "")],
        &["TESTING-FILES-FOUND-1"],
    ),
    // The import rule of a repository, written down in a document.
    (
        &[("docs/architecture.md", ""), ("src/server.ts", "")],
        &["ARCH-NO-CROSS-BOUNDARY-IMPORTS-1"],
    ),
    (
        &[(".github/pull_request_template.md", "")],
        &["PROC-PR-CONCURRENCY-1"],
    ),
    // ── Server frameworks ──
    (
        &[
            ("src/app.js", ""),
            ("package.json", r#"{"dependencies":{"express":"5.0.0"}}"#),
        ],
        &["@javascript:express"],
    ),
    (
        &[
            ("src/orders.controller.ts", ""),
            (
                "package.json",
                r#"{"dependencies":{"@nestjs/core":"11.0.0"}}"#,
            ),
        ],
        &["@javascript:nest", "JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1"],
    ),
    (
        &[
            ("shop/settings.py", ""),
            ("requirements.txt", "Django==5.2\n"),
        ],
        &["@python:django", "JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1"],
    ),
    (
        &[
            ("app/main.py", ""),
            ("requirements.txt", "fastapi==0.120\n"),
        ],
        &["@python:fastapi", "JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1"],
    ),
    (
        &[
            ("app/__init__.py", ""),
            ("requirements.txt", "Flask==3.1\n"),
        ],
        &["@python:flask", "JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1"],
    ),
    (
        &[
            ("app/__init__.py", ""),
            ("requirements-prod.txt", "Flask==3.1\n"),
        ],
        &["@python:flask"],
    ),
    // ── Pages ──
    (&[("src/App.jsx", ""), ("package.json", REACT)], PAGE_RULES),
    (
        &[("src/App.tsx", PAGE_CODE), ("package.json", REACT)],
        &["@javascript:react"],
    ),
    (&[("src/App.vue", ""), ("package.json", VUE)], PAGE_RULES),
    (
        &[("src/App.vue", ""), ("package.json", VUE)],
        &["@javascript:vue"],
    ),
    (
        &[("app/pages/index.vue", ""), ("package.json", NUXT)],
        PAGE_RULES,
    ),
    (
        &[("app/pages/index.vue", ""), ("package.json", NUXT)],
        &["@javascript:vue"],
    ),
    (
        &[("src/routes/+page.svelte", ""), ("package.json", SVELTE)],
        PAGE_RULES,
    ),
    (
        &[("src/app/app.ts", ""), ("package.json", ANGULAR)],
        PAGE_RULES,
    ),
    (
        &[("src/app/app.ts", ""), ("package.json", ANGULAR)],
        &["@javascript:angular"],
    ),
    (
        &[
            ("src/app/boats.component.html", ""),
            ("package.json", ANGULAR),
        ],
        &[
            "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
            "UI-STABLE-LIST-KEYS-1",
        ],
    ),
    (
        &[("app/page.tsx", ""), ("package.json", NEXT)],
        &["@javascript:next"],
    ),
    (
        &[
            ("src/store.ts", ""),
            (
                "package.json",
                r#"{"dependencies":{"@reduxjs/toolkit":"2.0.0"}}"#,
            ),
        ],
        &["@javascript:redux"],
    ),
    // The page that a single-page app sends first.
    (
        &[("index.html", ""), ("package.json", REACT)],
        &[
            "UI-PUBLIC-PAGES-IN-HTML-1",
            "UI-DOWNLOAD-NEEDED-CODE-1",
            "UI-CONSENT-GATED-1",
        ],
    ),
    (
        &[("content/privacy.md", ""), ("package.json", NEXT)],
        &["UI-CONSENT-GATED-1"],
    ),
    // ── Databases ──
    (
        SQL,
        &[
            "@sql",
            "ARCH-DESTRUCTIVE-MIGRATION-1",
            "ARCH-EXACT-DECIMALS-1",
            "ARCH-PRIVILEGED-FIELD-WRITE-1",
            "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
            "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1",
            "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
            "SUPABASE-FUNC-SEARCH-PATH-1",
            "SUPABASE-RLS-ENABLED-1",
        ],
    ),
    (PYTHON, &["@sql"]),
    (
        &[
            ("prisma/schema.prisma", "model Order {\n  id Int @id\n}\n"),
            ("src/server.ts", ""),
        ],
        &["@sql"],
    ),
    // ── Supabase ──
    (
        &[("supabase/migrations/0001_first.sql", "")],
        &[
            "@supabase:rls",
            "@supabase:database-functions",
            "SUPABASE-AUTH-ANON-SIGNIN-1",
            "SUPABASE-AUTH-MFA-PRIVILEGED-1",
            "SUPABASE-AUTH-USERS-EXPOSED-1",
            "SUPABASE-EXPOSURE-MATVIEW-1",
            "SUPABASE-REALTIME-AUTHORIZATION-1",
            "SUPABASE-REALTIME-CHANNEL-SCOPE-1",
            "SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1",
            "SUPABASE-STORAGE-OBJECT-POLICY-1",
            "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
            "SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1",
        ],
    ),
    (
        &[("supabase/config.toml", "")],
        &[
            "ARCH-IAC-1",
            "SUPABASE-AUTH-ANON-SIGNIN-1",
            "SUPABASE-AUTH-EDGE-JWT-1",
            "SUPABASE-AUTH-EMAIL-CONFIRMATION-1",
            "SUPABASE-AUTH-PASSWORD-POLICY-1",
            "SUPABASE-AUTH-SESSION-LIFETIME-1",
            "SUPABASE-EXPOSURE-SCHEMAS-1",
            "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
        ],
    ),
    (
        &[("src/lib/client.ts", ""), ("package.json", SUPABASE_JS)],
        &[
            "@supabase:realtime",
            "@supabase:secrets",
            "SUPABASE-AUTH-GETSESSION-SERVER-1",
            "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
            "SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1",
            "SUPABASE-STORAGE-KEY-SANITIZATION-1",
            "SUPABASE-STORAGE-SIGNED-URL-1",
        ],
    ),
    (
        &[
            ("app/files.py", ""),
            ("requirements.txt", "supabase==2.20.0\n"),
        ],
        &[
            "@supabase:secrets",
            "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
            "SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1",
            "SUPABASE-STORAGE-KEY-SANITIZATION-1",
            "SUPABASE-STORAGE-SIGNED-URL-1",
        ],
    ),
    (
        &[(
            "supabase/functions/pay/index.ts",
            "import { createClient } from \"jsr:@supabase/supabase-js@2\";\n",
        )],
        &[
            "SUPABASE-AUTH-EDGE-JWT-1",
            "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
        ],
    ),
    (
        &[(
            "infra/main.tf",
            "resource \"supabase_settings\" \"live\" {}\n",
        )],
        &[
            "SUPABASE-AUTH-SESSION-LIFETIME-1",
            "SUPABASE-EXPOSURE-SCHEMAS-1",
        ],
    ),
    // ── Firebase ──
    (
        &[("firestore.rules", "service cloud.firestore {}\n")],
        &[
            "ARCH-PRIVILEGED-FIELD-WRITE-1",
            "FIREBASE-ADMIN-CLAIMS-1",
            "FIREBASE-RULES-AUTH-ONLY-1",
            "FIREBASE-RULES-FIELD-VALIDATION-1",
            "FIREBASE-RULES-OPEN-1",
            "FIREBASE-RULES-OWNERSHIP-1",
            "FIREBASE-RULES-RECURSIVE-WILDCARD-1",
            "FIREBASE-RULES-TEST-MODE-1",
            "FIREBASE-RULES-TESTS-1",
        ],
    ),
    (
        &[("storage.rules", "service firebase.storage {}\n")],
        &["ARCH-REQUEST-LIMITS-1", "FIREBASE-STORAGE-RULES-OPEN-1"],
    ),
    (
        &[("database.rules.json", "{\"rules\":{}}")],
        &["FIREBASE-RTDB-RULES-OPEN-1"],
    ),
    (
        &[("src/firebase.ts", ""), ("package.json", FIREBASE_JS)],
        &["FIREBASE-ADMIN-SDK-CLIENT-1", "FIREBASE-APP-CHECK-1"],
    ),
    (
        &[
            ("functions/src/index.ts", ""),
            (
                "functions/package.json",
                r#"{"dependencies":{"firebase-functions":"7.0.0"}}"#,
            ),
        ],
        &["FIREBASE-FUNCTIONS-AUTH-1", "ARCH-FETCH-THEN-AUTHORIZE-1"],
    ),
    // ── AI ──
    (
        &[
            ("src/ask.ts", ""),
            ("package.json", r#"{"dependencies":{"openai":"6.0.0"}}"#),
        ],
        &["@ai-app"],
    ),
    (
        &[
            ("app/ask.py", ""),
            ("requirements.txt", "anthropic==0.70\n"),
        ],
        &["@ai-app"],
    ),
    (
        &[
            ("app/agent.py", ""),
            ("requirements.txt", "openai-agents==0.6\n"),
        ],
        &["AI-APP-TOOLS-ASK-FIRST-1", "AI-APP-MODEL-USE-BOUNDED-1"],
    ),
    (
        &[
            ("src/agent.ts", ""),
            (
                "package.json",
                r#"{"dependencies":{"@ai-sdk/anthropic":"3.0.0"}}"#,
            ),
        ],
        &["AI-APP-TOOLS-ASK-FIRST-1", "AI-APP-MODEL-USE-BOUNDED-1"],
    ),
    (
        &[
            ("PRIVACY.md", ""),
            ("requirements.txt", "openai==2.0\n"),
            ("app/ask.py", ""),
        ],
        &["AI-APP-PRIVACY-NOTICE-NAMES-AI-1"],
    ),
    (
        &[
            ("public/privacy.html", ""),
            ("requirements.txt", "openai==2.0\n"),
            ("app/ask.py", ""),
        ],
        &["AI-APP-PRIVACY-NOTICE-NAMES-AI-1"],
    ),
    // Settings of a coding agent in an app that uses no AI itself.
    (
        &[(".mcp.json", "{\"mcpServers\":{}}"), ("src/server.js", "")],
        &["AI-APP-NO-DANGEROUS-SETTINGS-1"],
    ),
    (
        &[(".claude/settings.json", "{}"), ("app/main.py", "")],
        &["AI-APP-NO-DANGEROUS-SETTINGS-1"],
    ),
    (
        &[
            (
                "Makefile",
                "agent:\n\tclaude --dangerously-skip-permissions\n",
            ),
            (".mcp.json", "{}"),
        ],
        &["AI-APP-NO-DANGEROUS-SETTINGS-1"],
    ),
    // ── CI ──
    (
        &[(".github/workflows/ci.yml", "on: push\n")],
        &["@ci-cd", "ARCH-IAC-1"],
    ),
    (
        &[(".gitlab-ci.yml", "test:\n  script: [make]\n")],
        &[
            "ARCH-IAC-1",
            "ARCH-TRIGGER-ENV-1",
            "CICD-NO-SECRET-LOGGING-1",
            "CICD-NO-SECRETS-ON-FORK-PR-1",
            "CICD-PRIVILEGED-DEPLOY-GATE-1",
            "CICD-SECRETS-VIA-SECRETS-STORE-1",
        ],
    ),
    (
        &[(".gitea/workflows/ci.yml", "on: push\n")],
        &[
            "ARCH-IAC-1",
            "CICD-LEAST-PRIVILEGE-TOKEN-1",
            "CICD-NO-SECRET-LOGGING-1",
            "CICD-NO-SECRETS-ON-FORK-PR-1",
            "CICD-PIN-THIRD-PARTY-ACTIONS-1",
        ],
    ),
    (
        &[(".forgejo/workflows/ci.yml", "on: push\n")],
        &[
            "ARCH-IAC-1",
            "CICD-NO-SECRETS-ON-FORK-PR-1",
            "CICD-PIN-THIRD-PARTY-ACTIONS-1",
        ],
    ),
    (
        &[(".buildkite/pipeline.yml", "steps: []\n")],
        &[
            "ARCH-IAC-1",
            "CICD-NO-SECRET-LOGGING-1",
            "CICD-PRIVILEGED-DEPLOY-GATE-1",
        ],
    ),
    (
        &[(".woodpecker.yml", "steps: []\n")],
        &[
            "ARCH-IAC-1",
            "CICD-NO-SECRET-LOGGING-1",
            "CICD-PRIVILEGED-DEPLOY-GATE-1",
        ],
    ),
    // An action of its own, published from a repository without workflows.
    (
        &[("action.yml", "name: x\nruns:\n  using: composite\n")],
        &[
            "CICD-NO-SECRETS-ON-FORK-PR-1",
            "CICD-PIN-THIRD-PARTY-ACTIONS-1",
        ],
    ),
    (
        &[("Makefile", ""), (".github/workflows/ci.yml", "on: push\n")],
        &[
            "ARCH-TRIGGER-ENV-1",
            "ARCH-TRUNK-SYNC-1",
            "CICD-SECRETS-VIA-SECRETS-STORE-1",
        ],
    ),
    (
        &[
            ("CONTRIBUTING.md", ""),
            (".github/workflows/ci.yml", "on: push\n"),
        ],
        &["ARCH-TRUNK-SYNC-1", "ARCH-IAC-1"],
    ),
    // ── Infrastructure ──
    (&[("infra/main.tf", "")], &["@iac", "@iac:terraform"]),
    (
        &[("Pulumi.yaml", "name: x\nruntime: nodejs\n")],
        &["ARCH-IAC-1"],
    ),
    (&[("cdk.json", "{}")], &["ARCH-IAC-1"]),
    (
        &[("template.yaml", "AWSTemplateFormatVersion: '2010-09-09'\n")],
        &["ARCH-IAC-1"],
    ),
    (
        &[("k8s/web.yaml", "apiVersion: apps/v1\nkind: Deployment\n")],
        &["ARCH-IAC-1"],
    ),
    (&[("compose.yaml", "services: {}\n")], &["ARCH-IAC-1"]),
    (
        &[("docker-compose.prod.yml", "services: {}\n")],
        &["ARCH-IAC-1"],
    ),
    (&[("fly.toml", "app = \"x\"\n")], &["ARCH-IAC-1"]),
    (&[("fly.staging.toml", "app = \"x\"\n")], &["ARCH-IAC-1"]),
    (&[("render.yaml", "services: []\n")], &["ARCH-IAC-1"]),
    (&[("vercel.json", "{}")], &["ARCH-IAC-1"]),
    (&[("netlify.toml", "[build]\n")], &["ARCH-IAC-1"]),
];

/// What an app that fits a rule's text doesn't get, and why it stays so for now. A line that is no
/// longer true fails the test: take it out.
const GAPS: &[(App, &[&str], &str)] = &[
    (
        &[("app/templates/book.html", ""), ("app/main.py", ""), ("requirements.txt", "Flask==3.1\n")],
        &["UI-CONSENT-GATED-1", "UI-PUBLIC-PAGES-IN-HTML-1"],
        "pages that a server writes turn on no page rule, because most of them speak of state in the \
         browser; whether these few should reach them is a decision about scope",
    ),
    (
        &[("src/pages/index.astro", ""), ("package.json", r#"{"dependencies":{"astro":"6.0.0"}}"#)],
        &["UI-PUBLIC-PAGES-IN-HTML-1", "UI-DOWNLOAD-NEEDED-CODE-1"],
        "Astro turns on no page rule: most of them don't name `.astro` files in their scope",
    ),
    (
        &[("src/app.tsx", ""), ("package.json", r#"{"dependencies":{"preact":"10.0.0"}}"#)],
        &["UI-STABLE-LIST-KEYS-1", "UI-SIDE-EFFECTS-1"],
        "Preact and Solid turn on no page rule, and no rule text names them",
    ),
    (
        &[("scripts/agent.sh", "claude --dangerously-skip-permissions -p fix\n")],
        &["AI-APP-NO-DANGEROUS-SETTINGS-1"],
        "a script that starts an agent is only read when the repository also holds an agent's \
         settings file or an AI library",
    ),
    (
        &[("app/main.py", ""), ("requirements/base.txt", "Django==5.2\n")],
        &["PYTHON-DJANGO-CSRF-AUTH-1"],
        "a list of packages in a folder `requirements/` has names of its own, such as `base.txt`",
    ),
];

struct Library {
    set: camerata_rules::RuleSet,
}

impl Library {
    async fn load() -> Self {
        let (set, errors) =
            camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        assert!(errors.is_empty(), "{errors:?}");
        Self { set }
    }

    /// The rules of a row by id.
    fn ids(&self, rules: &[&str]) -> Vec<String> {
        let mut ids = Vec::new();
        for entry in rules {
            match entry.strip_prefix('@') {
                Some(group) => {
                    let of_group = self.set.iter().filter(|r| r.domain == group);
                    let found: Vec<String> = of_group
                        .filter(|r| r.is_inspectable())
                        .map(|r| r.id.0.clone())
                        .collect();
                    assert!(!found.is_empty(), "no rule in {group}");
                    ids.extend(found);
                }
                None => ids.push((*entry).to_string()),
            }
        }
        ids
    }

    /// Why each rule in `ids` doesn't get the first file of `app`.
    fn missing(&self, app: App, ids: &[String]) -> Vec<String> {
        let files: Vec<(String, String)> = app
            .iter()
            .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
            .collect();
        let domains = domains_for_stack(&detect_stack("acme/app", &files));
        let proposed = propose_rules_from_library(&self.set, &[("acme/app".to_string(), domains)]);
        let (key, _) = &files[0];
        let read = crate::onboard::files::is_admissible_text(key);
        let mut missing = Vec::new();
        for id in ids {
            let rule = self.set.get_by_id(id).unwrap_or_else(|| panic!("no {id}"));
            // A rule that is off by default only has to be offered.
            let on = proposed
                .iter()
                .any(|p| p.id == *id && !p.repos.is_empty() && p.is_auto_recommended)
                || proposed.iter().any(|p| {
                    p.id == *id
                        && !p.repos.is_empty()
                        && (!rule.is_auto_recommended() || rule.is_opt_in_only())
                });
            let audited = AuditRule::new(id.clone(), "").with_applies_to(rule.applies_to.clone());
            let sent = files_for_rule(&audited, true, &files)
                .iter()
                .any(|(path, _)| path == key);
            if !(read && on && sent) {
                missing.push(format!(
                    "{id} for {key}: read {read}, offered {on}, sent {sent}"
                ));
            }
        }
        missing
    }
}

#[tokio::test]
async fn the_smallest_app_that_fits_a_rule_gets_it() {
    let library = Library::load().await;
    let missing: Vec<String> = ROWS
        .iter()
        .flat_map(|(app, rules)| library.missing(app, &library.ids(rules)))
        .collect();
    assert!(
        missing.is_empty(),
        "{} missing: {missing:#?}",
        missing.len()
    );
}

#[tokio::test]
async fn every_active_rule_for_these_stacks_has_a_smallest_app() {
    const OTHER: &[&str] = &["agentic", "rust", "go", "java", "csharp", "ruby"];
    let library = Library::load().await;
    let covered: BTreeSet<String> = ROWS
        .iter()
        .flat_map(|(_, rules)| library.ids(rules))
        .collect();
    let without: Vec<&str> = library
        .set
        .iter()
        .filter(|r| r.is_inspectable())
        .filter(|r| !OTHER.contains(&r.domain.split(':').next().unwrap_or_default()))
        .map(|r| r.id.0.as_str())
        .filter(|id| !covered.contains(*id))
        .collect();
    assert!(without.is_empty(), "{without:#?}");
}

#[tokio::test]
async fn a_known_gap_is_still_one() {
    let library = Library::load().await;
    for (app, rules, reason) in GAPS {
        let ids = library.ids(rules);
        assert_eq!(
            library.missing(app, &ids).len(),
            ids.len(),
            "{} is no gap any more: {reason}",
            app[0].0
        );
    }
}

/// Nothing here may turn a rule on for an app it doesn't fit.
#[test]
fn ordinary_files_that_only_look_alike_set_no_label() {
    for (path, text) in [
        ("docs/openapi.yaml", "openapi: 3.1.0\npaths: {}\n"),
        ("config/grafana.yaml", "apiVersion: 1\ndatasources: []\n"),
        ("src/composer.yml", "a: 1\n"),
        ("src/action.yml", "name: jump\n"),
        (
            "requirements.txt",
            "supabase-auth-helpers==1.0\n# supabase\n",
        ),
        (
            "pyproject.toml",
            "[project]\ndependencies = [\"my-supabase\"]\n",
        ),
        ("src/app.ts", "// see supabase.com\n"),
        (
            "infra/main.tf",
            "resource \"aws_db_instance\" \"supabase\" {}\n",
        ),
        ("src/settings.json", "{}"),
    ] {
        let files = [(path.to_string(), text.to_string())];
        let found = detect_stack("acme/app", &files).frameworks;
        let own: Vec<&String> = found.iter().filter(|f| *f != "Terraform").collect();
        assert!(own.is_empty(), "{path}: {own:?}");
    }
}
