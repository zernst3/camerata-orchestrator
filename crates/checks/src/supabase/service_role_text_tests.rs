//! `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1` against its own text: what it calls correct is held for a
//! reviewer with the reason, a name that only server files read weighs less, and look-alikes of
//! each still fire with full weight.

use super::service_role_client_checker::SupabaseServiceRoleClientChecker;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

/// The key that every local Supabase stack uses, as its documentation prints it: header, claims
/// (`supabase-demo`, `service_role`) and signature.
const DEMO: [&str; 3] = [
    "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
    "eyJpc3MiOiJzdXBhYmFzZS1kZW1vIiwicm9sZSI6InNlcnZpY2Vfcm9sZSIsImV4cCI6MTk4MzgxMjk5Nn0",
    "EGIM96RAZx35lJzdJsyH-qQwv8Hdp7fsn3W0YpN81IU",
];
const NAME: &str = "NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY";

fn check(files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    SupabaseServiceRoleClientChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// `quiet`, `held` (a reviewer sees why the text calls it correct) or the severity of the defect.
fn said(files: &[(&str, &str)]) -> &'static str {
    let found = check(files);
    assert!(found.len() < 2, "{found:#?}");
    let correct = "The rule text calls this correct because";
    match found.first() {
        None => "quiet",
        Some(v) if v.grade == ViolationGrade::Defect => v.severity,
        Some(v) if v.message.contains(correct) => "held",
        Some(_) => "review",
    }
}

#[test]
fn the_demo_key_of_the_local_stack_in_a_test_file_is_held() {
    let demo = format!("{NAME}={}\n", DEMO.join("."));
    let local = "VITE_KEY=sb_secret_N7UND0UgjKTVK-Uodkm0Hg_xSvEMPvz\n";
    for path in [".env.test", "apps/web/.env.test.local", "e2e/.env"] {
        assert_eq!(said(&[(path, &demo)]), "held", "{path}");
        assert_eq!(said(&[(path, local)]), "held", "{path}");
    }
}

#[test]
fn another_key_or_another_file_is_no_demo() {
    let demo = format!("{NAME}={}\n", DEMO.join("."));
    // A project that went live with the demo key is open to everyone.
    for path in [".env.production", ".env", ".env.local"] {
        assert_eq!(said(&[(path, &demo)]), "critical", "{path}");
    }
    // The name alone, another signature, and a comment that names the demo key.
    let other = format!(
        "{NAME}={}.{}.another-signature-0123456789\n",
        DEMO[0], DEMO[1]
    );
    let comment = format!("{NAME}=real # {}\n", DEMO.join("."));
    for line in [format!("{NAME}=\n"), other, comment] {
        assert_eq!(said(&[(".env.test", &line)]), "critical", "{line}");
    }
}

#[test]
fn the_role_of_another_service_is_held() {
    for name in [
        "NEXT_PUBLIC_AWS_SERVICE_ROLE_ARN",
        "VITE_IAM_SERVICE_ROLE",
        "VITE_ECS_SERVICE_ROLE_ARN",
    ] {
        let line = format!("{name}=arn\n");
        assert_eq!(said(&[(".env", &line)]), "held", "{name}");
    }
    for line in [
        "NEXT_PUBLIC_SERVICE_ROLE_KEY=\n",
        "NEXT_PUBLIC_SUPABASE_AWS_SERVICE_ROLE_KEY=\n",
        "VITE_WARNING_SERVICE_ROLE=\n",
    ] {
        assert_eq!(said(&[(".env", line)]), "critical", "{line}");
    }
    // The value is the key, whatever the name says.
    let key = camerata_secrets::fixtures::jwt(Some("service_role"));
    let line = format!("VITE_AWS_SERVICE_ROLE_ARN={key}\n");
    assert_eq!(said(&[(".env", &line)]), "critical");
}

#[test]
fn a_comment_behind_the_code_is_no_setting() {
    for line in [
        "export default { env: {} }; // never put NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY here",
        "  url: 'https://x.supabase.co', // not VITE_SUPABASE_SECRET_KEY",
    ] {
        assert_eq!(said(&[("next.config.js", line)]), "quiet", "{line}");
    }
    for line in [
        "  url: 'https://x.co', key: process.env.NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY,",
        "  a: `//`, NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY: k, // server only",
        "  re: /[//]/, b: NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY,",
        "  NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY: k,",
    ] {
        assert_eq!(said(&[("next.config.js", line)]), "critical", "{line}");
    }
    // JSON has no comments.
    let json = "{ \"a\": 1, // \"NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY\": \"x\" }";
    assert_eq!(said(&[("vercel.json", json)]), "critical");
}

#[test]
fn a_name_that_only_server_files_read_weighs_less_and_says_so() {
    let env = format!("{NAME}=\n");
    let read = format!("const key = process.env.{NAME};\n");
    let deno = format!("const key = Deno.env.get('{NAME}');\n");
    for path in [
        "app/api/users/route.ts",
        "src/app/(shop)/api/route.js",
        "pages/api/users.ts",
        "supabase/functions/sync/index.ts",
        "scripts/seed.ts",
    ] {
        let files = [(".env", env.as_str()), (path, read.as_str())];
        assert_eq!(said(&files), "high", "{path}");
        let message = &check(&files)[0].message;
        assert!(message.contains("Only server files read"), "{message}");
        assert!(!message.contains("already exposed"), "{message}");
    }
    let marked = format!("import 'server-only';\n{read}");
    let files = [
        (".env", env.as_str()),
        ("src/lib/admin.ts", marked.as_str()),
    ];
    assert_eq!(said(&files), "high");
    let files = [
        (".env", env.as_str()),
        ("supabase/functions/a/index.ts", deno.as_str()),
    ];
    assert_eq!(said(&files), "high");
}

#[test]
fn a_name_that_a_browser_file_may_read_keeps_its_weight() {
    let env = format!("{NAME}=\n");
    let read = format!("const key = process.env.{NAME};\n");
    let route = ("app/api/users/route.ts", read.as_str());
    let commented = format!("// import 'server-only';\n{read}");
    let whole = "console.log(import.meta.env);\n";
    let by_key = "const v = process.env[name];\n";
    let setting = format!("export default {{ env: {{ {NAME}: '' }} }};\n");
    for (path, text) in [
        ("components/admin.tsx", read.as_str()),
        ("src/lib/supabase.ts", &read),
        ("src/lib/admin.server.ts", &read),
        ("app/page.tsx", &read),
        ("src/lib/admin.ts", &commented),
        ("src/debug.ts", whole),
        ("src/env.js", by_key),
        ("src/routes/+page.svelte", &read),
        ("next.config.js", &setting),
    ] {
        let files = [(".env", env.as_str()), route, (path, text)];
        let found = check(&files);
        assert!(found.iter().all(|v| v.severity == "critical"), "{path}");
    }
    // Nothing reads it: the code does not show who will. A comment reads nothing.
    assert_eq!(said(&[(".env", &env)]), "critical");
    let comment = format!("// {NAME}\n");
    let files = [
        (".env", env.as_str()),
        ("app/api/users/route.ts", comment.as_str()),
    ];
    assert_eq!(said(&files), "critical");
}
