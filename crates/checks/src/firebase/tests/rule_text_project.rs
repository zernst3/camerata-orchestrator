//! ADMIN-SDK-CLIENT, RULES-TESTS, APP-CHECK and FUNCTIONS-AUTH against their own texts: what a text
//! calls correct is held for a reviewer with the reason, and look-alikes of it still fire.

use super::{files, said};
use crate::arch_checker::{ArchChecker, RepoView};
use crate::firebase::{
    FirebaseAdminSdkClientChecker, FirebaseFunctionsChecker, FirebaseRulesTestsChecker,
    RULE_ADMIN_SDK_CLIENT, RULE_APP_CHECK, RULE_FUNCTIONS_AUTH, RULE_RULES_TESTS,
};

fn judge(checker: &dyn ArchChecker, rule: &str, repo: &[(&str, &str)]) -> &'static str {
    let repo = files(repo);
    let all = checker.check(&RepoView {
        spec: "t/r",
        files: &repo,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    said(&all, rule)
}

// ── ADMIN-SDK-CLIENT ────────────────────────────────────────────────────────────────────────

const VITE: &str = r#"{ "devDependencies": { "vite": "5" } }"#;
const EXPRESS: &str = r#"{ "dependencies": { "express": "4" } }"#;
const FUNCTIONS: &str = r#"{ "dependencies": { "firebase-functions": "5" } }"#;
const IMPORT: &str = "import admin from 'firebase-admin';\nadmin.initializeApp();\n";

fn admin(repo: &[(&str, &str)]) -> &'static str {
    judge(&FirebaseAdminSdkClientChecker, RULE_ADMIN_SDK_CLIENT, repo)
}

#[test]
fn a_public_folder_inside_server_code_is_held() {
    for (manifest, path) in [
        (EXPRESS, "src/public/orders.ts"),
        (EXPRESS, "src/www/start.ts"),
        (FUNCTIONS, "src/http/public/list.ts"),
        (VITE, "server/static/files.ts"),
    ] {
        let repo = [("package.json", manifest), (path, IMPORT)];
        assert_eq!(admin(&repo), "held", "{path}");
    }
    let repo = [
        ("package.json", VITE),
        ("functions/package.json", FUNCTIONS),
        ("functions/src/public/list.ts", IMPORT),
    ];
    assert_eq!(admin(&repo), "held");
}

#[test]
fn a_server_folder_in_a_browser_package_is_held() {
    for path in ["src/server/db.ts", "src/api/users/list.ts"] {
        let repo = [("package.json", VITE), (path, IMPORT)];
        assert_eq!(admin(&repo), "held", "{path}");
    }
}

#[test]
fn an_import_of_types_only_is_quiet() {
    for import in [
        "import { type App } from 'firebase-admin/app';",
        "import { type App, type AppOptions as Options } from 'firebase-admin/app';",
        "export type { App } from 'firebase-admin/app';",
    ] {
        let repo = [("package.json", VITE), ("src/app.ts", import)];
        assert_eq!(admin(&repo), "quiet", "{import}");
    }
}

#[test]
fn browser_code_that_looks_like_server_code_still_fires() {
    let client = format!("'use client';\n{IMPORT}");
    let mixed = "import { type App, getApps } from 'firebase-admin/app';\n";
    let value = "import { App } from 'firebase-admin/app';\n";
    for (manifest, path, source) in [
        // The folder that is served, also of a server package.
        (EXPRESS, "public/js/app.js", IMPORT),
        (FUNCTIONS, "static/app.js", IMPORT),
        // No server in the package, or a folder that only sounds like one.
        (VITE, "src/public/app.ts", IMPORT),
        (VITE, "src/server-status/panel.ts", IMPORT),
        (VITE, "src/components/api/list.ts", IMPORT),
        (VITE, "src/server.ts", IMPORT),
        // The directive decides, whatever the folder.
        (VITE, "src/server/form.tsx", client.as_str()),
        (EXPRESS, "src/public/form.tsx", client.as_str()),
        // One name of the import is there at run time.
        (VITE, "src/app.ts", mixed),
        (VITE, "src/app.ts", value),
    ] {
        let repo = [("package.json", manifest), (path, source)];
        assert_eq!(admin(&repo), "high", "{path}: {source}");
    }
}

// ── RULES-TESTS ─────────────────────────────────────────────────────────────────────────────

const CONFIG: &str = r#"{ "firestore": { "rules": "a.rules" }, "storage": { "rules": "b.rules" }, "database": { "rules": "c.json" } }"#;
const OPEN_NODE: &str = r#"{ "rules": { "a": { "b": { ".read": "auth != null" } } } }"#;
const SHUT_NODE: &str = r#"{ "rules": { ".read": false, "a": { ".write": "false" } } }"#;

fn firestore(allow: &str) -> String {
    format!("service cloud.firestore {{\n  match /databases/{{d}}/documents {{\n    function no() {{ return false; }}\n    function isOk() {{ return true; }}\n    match /a/{{x}} {{ {allow} }}\n  }}\n}}\n")
}

fn rules_tests(allow: &str, node: &str, more: &[(&str, &str)]) -> &'static str {
    let a = firestore(allow);
    let b = "service firebase.storage { match /b/{b}/o { match /{all=**} { allow read, write: if false; } } }";
    let mut repo = vec![
        ("firebase.json", CONFIG),
        ("a.rules", a.as_str()),
        ("b.rules", b),
        ("c.json", node),
    ];
    repo.extend(more);
    judge(&FirebaseRulesTestsChecker, RULE_RULES_TESTS, &repo)
}

#[test]
fn rules_that_refuse_everything_need_no_tests() {
    for allow in ["", "allow read, write: if false;", "allow read: if no();"] {
        assert_eq!(rules_tests(allow, SHUT_NODE, &[]), "held", "{allow}");
    }
}

#[test]
fn rules_that_let_someone_in_need_tests() {
    for allow in [
        "allow read: if isOk();",
        "allow read, write: if false; allow get: if request.auth.uid == x;",
        "allow read: if false || request.auth != null;",
        "allow read;",
        // Not read in full, so nothing says that it refuses.
        "allow read: if false; allow oops",
    ] {
        assert_eq!(rules_tests(allow, SHUT_NODE, &[]), "medium", "{allow}");
    }
    assert_eq!(rules_tests("", OPEN_NODE, &[]), "medium");
    assert_eq!(rules_tests("", "{ \"rules\": ", &[]), "medium");
}

#[test]
fn tests_with_another_library_are_held() {
    for (path, test) in [
        (
            "integration_test/rules_test.dart",
            "FirebaseFirestore.instance.useFirestoreEmulator('localhost', 8080);\nexpect(e.code, 'permission-denied');\n",
        ),
        (
            "tests/rules.test.ts",
            "connectFirestoreEmulator(db, 'localhost', 8080);\nawait expect(getDoc(x)).rejects.toThrow(/PERMISSION_DENIED/);\n",
        ),
        (
            "tests/test_rules.py",
            "HOST = os.environ['FIRESTORE_EMULATOR_HOST']\nassert r.status == 'PERMISSION_DENIED'\n",
        ),
    ] {
        assert_eq!(rules_tests("allow read;", SHUT_NODE, &[(path, test)]), "held", "{path}");
    }
    // The emulator without a refusal may test the app and not the rules.
    let app = [(
        "tests/a.test.ts",
        "connectFirestoreEmulator(db, 'localhost', 8080);\n",
    )];
    assert_eq!(rules_tests("allow read;", SHUT_NODE, &app), "review");
}

#[test]
fn code_that_only_looks_like_a_test_of_the_rules_does_not_count() {
    let refusal = "expect(e.code).toBe('permission-denied');\n";
    let source = format!("connectFirestoreEmulator(db, 'localhost', 8080);\n{refusal}");
    let sign_in = format!("connectAuthEmulator(auth, 'http://localhost:9099');\n{refusal}");
    let comment = format!("// connectFirestoreEmulator(db, 'localhost', 8080);\n{refusal}");
    // The Admin SDK passes every rule, also in the emulator.
    let server = "import admin from 'firebase-admin';\nprocess.env.FIRESTORE_EMULATOR_HOST = 'localhost:8080';\n";
    for (path, text) in [
        ("src/firebase.ts", source.as_str()),
        ("tests/login.test.ts", &sign_in),
        ("tests/rules.test.ts", &comment),
        ("tests/orders.test.ts", server),
        ("tests/errors.test.ts", refusal),
        ("node_modules/x/tests/a.test.ts", &source),
    ] {
        assert_eq!(
            rules_tests("allow read;", SHUT_NODE, &[(path, text)]),
            "medium",
            "{path}"
        );
    }
}

// ── APP-CHECK ───────────────────────────────────────────────────────────────────────────────

const START: &str =
    "import { initializeApp } from 'firebase/app';\nexport const app = initializeApp({});\n";

fn app_check(more: &[(&str, &str)]) -> &'static str {
    let mut repo = vec![("src/firebase.ts", START)];
    repo.extend(more);
    judge(&FirebaseFunctionsChecker, RULE_APP_CHECK, &repo)
}

#[test]
fn an_app_that_calls_no_data_service_is_held() {
    for service in ["auth", "analytics", "messaging"] {
        let import = format!("import {{ x }} from 'firebase/{service}';\n");
        assert_eq!(app_check(&[("src/a.ts", &import)]), "held", "{service}");
    }
}

#[test]
fn an_app_that_may_call_a_data_service_is_not_held() {
    let auth = "import { getAuth } from 'firebase/auth';\n";
    assert_eq!(app_check(&[]), "review");
    for source in [
        "import { getFirestore } from 'firebase/firestore';\n",
        "import { getStorage } from '@firebase/storage';\n",
        "import 'firebase/compat/database';\n",
        "const { httpsCallable } = await import('firebase/functions');\n",
        "fetch('https://firestore.googleapis.com/v1/projects/x');\n",
        "fetch('https://x.firebaseio.com/a.json');\n",
    ] {
        let repo = [("src/a.ts", auth), ("src/b.ts", source)];
        assert_eq!(app_check(&repo), "review", "{source}");
    }
}

// ── FUNCTIONS-AUTH ──────────────────────────────────────────────────────────────────────────

fn function(check: &str) -> &'static str {
    let source = format!("import {{ onRequest }} from 'firebase-functions/v2/https';\nimport {{ getFirestore }} from 'firebase-admin/firestore';\nconst db = getFirestore();\nexport const sync = onRequest(async (req, res) => {{\n  {check}\n  await db.collection('orders').add(req.body);\n}});\n");
    let repo = [
        ("functions/package.json", FUNCTIONS),
        ("functions/src/index.ts", source.as_str()),
    ];
    judge(&FirebaseFunctionsChecker, RULE_FUNCTIONS_AUTH, &repo)
}

#[test]
fn a_function_that_compares_a_shared_secret_is_held() {
    for check in [
        "if (req.get('x-key') !== process.env.SYNC_KEY) { res.status(403).end(); return; }",
        "const key = req.headers['x-key'];\n  if (key !== syncSecret.value()) return res.sendStatus(401);",
        "if (`Bearer ${process.env.SYNC_TOKEN}` !== req.headers.authorization) return res.sendStatus(401);",
    ] {
        assert_eq!(function(check), "held", "{check}");
    }
}

#[test]
fn a_comparison_that_is_no_shared_secret_is_not_held() {
    for check in [
        "",
        "if (process.env.NODE_ENV !== 'production') console.log(req.headers);",
        "if (req.get('x-version') !== process.env.APP_VERSION) return res.sendStatus(400);",
        "const key = process.env.SYNC_KEY; console.log(req.headers);",
        "if (process.env.SYNC_KEY === undefined) console.log(req.headers);",
        "// if (req.get('x-key') !== process.env.SYNC_KEY) return;",
        "if (mode === process.env.TOKEN_MODE) return;",
    ] {
        assert_eq!(function(check), "review", "{check}");
    }
}
