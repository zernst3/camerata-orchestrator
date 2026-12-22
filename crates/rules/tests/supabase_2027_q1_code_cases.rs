//! One correct and one unsafe piece of code for each Supabase rule that a model judges and whose
//! correction changes what is reported (#1221, #1638). They are the input of the run with a real
//! model that decides whether a rule lands. No model runs here: this test holds that each unsafe
//! case has a fault the rule names, that the correct case does not have it, and that no case is left
//! out. `shared.config.toml` is the `supabase/config.toml` that a pair without settings of its own
//! stands next to, `shared.deploy.yml` the workflow that pushes the settings and `shared.billing.sql`
//! the migration beside the pair for the exposed schemas. The rules with a check in code have their
//! planted code beside that check.

use camerata_rules::{corpus_path, load_corpus, Rule};
use std::path::PathBuf;

struct Case {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_unsafe.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the correct case has: the safe form.
    allowed: &'static str,
    /// Code only the unsafe case has.
    fault: &'static str,
    /// What the rule says about that fault.
    named: &'static str,
}

const CASES: &[Case] = &[
    Case {
        rule: "SUPABASE-AUTH-SESSION-LIFETIME-1",
        name: "session_lifetime",
        ext: "config.jsonc",
        allowed: "\"enable_refresh_token_rotation\": true",
        fault: "\"enable_refresh_token_rotation\": false",
        named: "`enable_refresh_token_rotation` is off",
    },
    Case {
        rule: "SUPABASE-EXPOSURE-SCHEMAS-1",
        name: "exposed_schemas",
        ext: "config.jsonc",
        allowed: "\"graphql_public\"]",
        fault: "\"billing\"]",
        named: "Every schema added beyond that default becomes reachable through the API",
    },
    Case {
        rule: "SUPABASE-AUTH-EDGE-JWT-1",
        name: "edge_jwt",
        ext: "ts",
        allowed: "auth: [\"user\", \"secret\"]",
        fault: "auth: \"none\"",
        named: "or only `withSupabase({ auth: 'none' })`",
    },
    Case {
        rule: "SUPABASE-AUTH-ANON-SIGNIN-1",
        name: "anon_signin",
        ext: "sql",
        allowed: "as restrictive for insert to authenticated",
        fault: "create policy \"signed in users request payouts\"",
        named: "none of them reference `is_anonymous` or call a helper that does",
    },
    Case {
        rule: "SUPABASE-AUTH-EMAIL-CONFIRMATION-1",
        name: "email_confirmation",
        ext: "config.jsonc",
        allowed: "\"enable_confirmations\": true",
        fault: "\"enable_confirmations\": false",
        named: "The configuration pushed to the remote project keeps `enable_confirmations = false`",
    },
    Case {
        rule: "SUPABASE-AUTH-PASSWORD-POLICY-1",
        name: "password_policy",
        ext: "config.jsonc",
        allowed: "\"minimum_password_length\": 12",
        fault: "\"minimum_password_length\": 6",
        named: "sets `minimum_password_length` to at least 8",
    },
    Case {
        rule: "SUPABASE-EXPOSURE-MATVIEW-1",
        name: "matview",
        ext: "sql",
        allowed: "revoke select on public.customer_totals",
        fault: "with (security_invoker = on)",
        named: "A `security_invoker` view over it filters no rows",
    },
    Case {
        rule: "SUPABASE-RLS-DISABLED-NOT-RESTORED-1",
        name: "rls_restored",
        ext: "sql",
        allowed: "alter table public.invoices enable",
        fault: "alter table public.customers enable",
        named: "it names the SAME table that was disabled",
    },
    Case {
        rule: "SUPABASE-STORAGE-OBJECT-POLICY-1",
        name: "object_policy",
        ext: "sql",
        allowed: "= (select auth.jwt()->>'sub')",
        fault: "(storage.foldername(name))[1] = 'uploads'",
        named: "names a place and not a person",
    },
    Case {
        rule: "SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1",
        name: "upload_constraints",
        ext: "ts",
        allowed: "allowedMimeTypes: [\"image/*\"]",
        fault: "return file.size < 10_000_000",
        named: "File size and content type are checked only in application code",
    },
    Case {
        rule: "SUPABASE-AUTH-USERS-EXPOSED-1",
        name: "users_exposed",
        ext: "sql",
        allowed: "with (security_invoker = on)",
        fault: "create view public.members as",
        named: "An exposed-schema view without `security_invoker` selects from `auth.users`",
    },
    Case {
        rule: "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
        name: "secret_key",
        ext: "ts",
        allowed: "invoice?.owner_id !== userId",
        fault: "const { error } = await admin",
        named: "construct a client with a secret key or the legacy service_role key and act on it with no check of who is calling",
    },
    Case {
        rule: "SUPABASE-AUTH-GETSESSION-SERVER-1",
        name: "getsession_proxy",
        ext: "ts",
        allowed: "supabase.auth.getClaims()",
        fault: "supabase.auth.getSession()",
        named: "read the caller's identity from `getSession()` and authorize on it",
    },
    Case {
        rule: "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
        name: "public_bucket",
        ext: "config.jsonc",
        allowed: "\"invoices\": { \"public\": false",
        fault: "\"invoices\": { \"public\": true",
        named: "`public` set to true under `storage.buckets.<name>`",
    },
    Case {
        rule: "SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1",
        name: "realtime_payload",
        ext: "ts",
        allowed: "payload: { id: ticket.id, status: ticket.status }",
        fault: "payload: ticket,",
        named: "Broadcast sends the complete entity object",
    },
    Case {
        rule: "SUPABASE-AUTH-MFA-PRIVILEGED-1",
        name: "mfa_level",
        ext: "ts",
        allowed: "level?.currentLevel !== \"aal2\"",
        fault: "level?.nextLevel !== \"aal2\"",
        named: "not its `nextLevel`",
    },
    Case {
        rule: "SUPABASE-AUTH-REDIRECT-ALLOWLIST-1",
        name: "redirect_allowlist",
        ext: "config.jsonc",
        allowed: "\"https://app.acme.example/**\"",
        fault: "\"https://*.acme.example/**\"",
        named: "a wildcard on a host segment such as `https://*.ourapp.com`",
    },
];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus_fix_supabase")
}

fn read(file: &str) -> String {
    std::fs::read_to_string(folder().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Everything of `rule` that an inspection hands to the model.
fn judged_text(rule: &Rule) -> String {
    let mut text = vec![rule.title.clone()];
    text.extend(rule.qualifies().map(str::to_string));
    for option in &rule.options {
        text.push(option.label.clone());
        text.push(option.directive.clone());
    }
    // The texts wrap their lines, so a phrase is looked for with one space between two words.
    text.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
async fn each_unsafe_case_has_a_fault_its_rule_names_and_the_correct_case_does_not() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for case in CASES {
        let rule = corpus.get_by_id(case.rule).expect(case.rule);
        assert!(
            judged_text(rule).contains(case.named),
            "{}: does not say `{}`",
            case.rule,
            case.named
        );
        let right = read(&format!("{}_right.{}", case.name, case.ext));
        let faulty = read(&format!("{}_unsafe.{}", case.name, case.ext));
        assert!(right.contains(case.allowed), "{}: right", case.name);
        assert!(!right.contains(case.fault), "{}: right", case.name);
        assert!(faulty.contains(case.fault), "{}: unsafe", case.name);
        assert!(!faulty.contains(case.allowed), "{}: unsafe", case.name);
    }
}

#[test]
fn every_file_belongs_to_a_case() {
    let mut wanted = vec![
        "shared.billing.sql".to_string(),
        "shared.config.toml".to_string(),
        "shared.deploy.yml".to_string(),
    ];
    for case in CASES {
        wanted.push(format!("{}_right.{}", case.name, case.ext));
        wanted.push(format!("{}_unsafe.{}", case.name, case.ext));
    }
    let mut found: Vec<String> = std::fs::read_dir(folder())
        .expect("the folder")
        .map(|e| e.expect("an entry").file_name().into_string().unwrap())
        .collect();
    wanted.sort();
    found.sort();
    assert_eq!(found, wanted);
}

/// The code has to show why a case is correct. A comment may only name the file that comes next, so
/// that a model never takes the answer from a sentence no code holds.
#[test]
fn a_comment_in_a_case_only_names_a_file() {
    for entry in std::fs::read_dir(folder()).expect("the folder") {
        let file = entry.expect("an entry").file_name().into_string().unwrap();
        for line in read(&file).lines() {
            let line = format!(" {}", line.trim());
            for sign in [" // ", " # ", " -- ", " /*", " {/*", " <!--"] {
                if let Some((_, comment)) = line.split_once(sign) {
                    let names_a_file = comment.contains('.') && !comment.contains(' ');
                    assert!(names_a_file, "{file}: `{}`", line.trim());
                }
            }
        }
    }
}
