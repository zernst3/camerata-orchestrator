//! `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1` against its own text: what it calls correct is held for a
//! reviewer with the reason, and look-alikes of each still fire.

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
fn a_line_of_a_build_file_is_read_to_its_end() {
    for line in [
        // In a comment. Where one begins is not worked out: quotes in a pattern and backslashes
        // make a setting look like one.
        "export default { env: {} }; // never put NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY here",
        "  url: 'https://x.supabase.co', // not VITE_SUPABASE_SECRET_KEY",
        "  s: /[']/, u: 'x // y', env: { K: process.env.NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY },",
        "  a: 'x\\\\', b: ' // ', k: process.env.NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY,",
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
fn a_reader_on_the_server_says_nothing_about_the_browser() {
    let env = format!("{NAME}=\n");
    let answer =
        format!("export const GET = () => Response.json({{ key: process.env.{NAME} }});\n");
    let script = format!("writeFileSync('public/env.js', `window.k='${{process.env.{NAME}}}'`);\n");
    let read = format!("import 'server-only';\nconst key = process.env.{NAME};\n");
    for (path, text) in [
        ("app/api/key/route.ts", &answer),
        ("scripts/env.ts", &script),
        ("src/lib/admin.ts", &read),
        ("supabase/functions/sync/index.ts", &read),
    ] {
        let files = [(".env", env.as_str()), (path, text.as_str())];
        assert_eq!(said(&files), "critical", "{path}");
    }
    // Nuxt and SvelteKit send every such variable to the browser under another name or as a whole.
    let nuxt = "NUXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=\n";
    let page = "const key = useRuntimeConfig().public.supabaseServiceRoleKey;\n";
    let seed = "const key = process.env.NUXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY;\n";
    let files = [
        (".env", nuxt),
        ("scripts/seed.ts", seed),
        ("pages/index.vue", page),
    ];
    assert_eq!(said(&files), "critical");
}

#[test]
fn a_word_for_a_cloud_in_the_name_does_not_say_what_the_value_is() {
    for line in [
        "NEXT_PUBLIC_K8S_SERVICE_ROLE_KEY=\n",
        "VITE_GCP_SERVICE_ROLE_KEY=${KEY}\n",
        "VITE_AWS_SB_SERVICE_ROLE_KEY=changeme\n",
        "NEXT_PUBLIC_AWS_SERVICE_ROLE_ARN=arn\n",
        "VITE_ECS_SERVICE_ROLE_ARN=\n",
        "VITE_SERVICE_ROLE_KEY=x # arn:aws:iam::1:role/build\n",
    ] {
        assert_eq!(said(&[(".env", line)]), "critical", "{line}");
    }
    let role = "VITE_BUILD_SERVICE_ROLE=arn:aws:iam::123456789012:role/build\n";
    assert_eq!(said(&[(".env", role)]), "held");
}
