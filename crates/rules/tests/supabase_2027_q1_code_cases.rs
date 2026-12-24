//! One correct and one unsafe piece of code for each Supabase rule that a model judges and whose
//! correction changes what is reported (#1221, #1638). They are the input of the run with a real
//! model that decides whether a rule lands. No model runs here: this test holds that each unsafe
//! case has a fault the rule names, that the correct case does not have it, and that no case is left
//! out. `shared.config.toml` is the `supabase/config.toml` that a pair without settings of its own
//! stands next to, `shared.deploy.yml` the workflow that pushes the settings and `shared.billing.sql`
//! the migration beside the pair for the exposed schemas. The rules with a check in code have their
//! planted code beside that check.
//!
//! The pairs in `SILENT` hold no fault and end in `_right` and `_other`. They show code that a rule
//! leaves alone.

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
        named: "`enable_refresh_token_rotation = false` (`refresh_token_rotation_enabled` in Terraform) in the `[auth]` settings of a live project",
    },
    Case {
        rule: "SUPABASE-AUTH-EDGE-JWT-1",
        name: "edge_jwt",
        ext: "ts",
        allowed: "auth: [\"user\", \"secret\"]",
        fault: "auth: \"none\"",
        named: "`withSupabase({ auth: 'none' })` checks nothing",
    },
    Case {
        rule: "SUPABASE-AUTH-EMAIL-CONFIRMATION-1",
        name: "email_confirmation",
        ext: "config.jsonc",
        allowed: "\"enable_confirmations\": true",
        fault: "\"enable_confirmations\": false",
        named: "`enable_confirmations = false` under `[auth.email]` in the settings of a live project",
    },
    Case {
        rule: "SUPABASE-AUTH-PASSWORD-POLICY-1",
        name: "password_policy",
        ext: "config.jsonc",
        allowed: "\"minimum_password_length\": 12",
        fault: "\"minimum_password_length\": 6",
        named: "below 8 in the `[auth]` settings of a live project, such as the 6 that `supabase init` writes",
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
        rule: "SUPABASE-RLS-ENABLED-1",
        name: "rls_restored",
        ext: "sql",
        allowed: "alter table public.invoices enable",
        fault: "alter table public.customers enable",
        named: "nothing switched it on again, often because the enable statement names another table",
    },
    Case {
        rule: "SUPABASE-STORAGE-OBJECT-POLICY-1",
        name: "object_policy",
        ext: "sql",
        allowed: "= (select auth.jwt()->>'sub')",
        fault: "(storage.foldername(name))[1] = 'uploads'",
        named: "doesn't tie the file to the caller (`true`, only `bucket_id = '...'` or a fixed folder name)",
    },
    Case {
        rule: "SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1",
        name: "upload_constraints",
        ext: "ts",
        allowed: "allowedMimeTypes: [\"image/*\"]",
        fault: "return file.size < 10_000_000",
        named: "with neither a size limit nor a list of types, users upload into it directly, and at most a check in the browser or the app looks at the file",
    },
    Case {
        rule: "SUPABASE-AUTH-USERS-EXPOSED-1",
        name: "users_exposed",
        ext: "sql",
        allowed: "with (security_invoker = on)",
        fault: "create view public.members as",
        named: "selects from `auth.users` without `security_invoker` and without limiting the rows to the caller",
    },
    Case {
        rule: "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
        name: "secret_key",
        ext: "ts",
        allowed: "invoice?.owner_id !== userId",
        fault: "const { error } = await admin",
        named: "uses a client with a secret key on private data and doesn't check whether this caller may do that",
    },
    Case {
        rule: "SUPABASE-AUTH-GETSESSION-SERVER-1",
        name: "getsession_proxy",
        ext: "ts",
        allowed: "supabase.auth.getClaims()",
        fault: "supabase.auth.getSession()",
        named: "a decision on the server that rests on `getSession()`: whether somebody is logged in",
    },
    Case {
        rule: "SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1",
        name: "realtime_payload",
        ext: "ts",
        allowed: "payload: { id: ticket.id, status: ticket.status }",
        fault: "payload: ticket,",
        named: "carries the field, or the whole record with it, to a topic whose members must not see it",
    },
    Case {
        rule: "SUPABASE-AUTH-MFA-PRIVILEGED-1",
        name: "mfa_level",
        ext: "ts",
        allowed: "level?.currentLevel !== \"aal2\"",
        fault: "level?.nextLevel !== \"aal2\"",
        named: "`nextLevel` only says that a factor is set up; `currentLevel` counts",
    },
    Case {
        rule: "SEC-SIGNIN-RETURN-ADDRESS-EXACT-1",
        name: "redirect_allowlist",
        ext: "config.jsonc",
        allowed: "\"https://app.acme.example/**\"",
        fault: "\"https://*.acme.example/**\"",
        named: "`https://*.vercel.app/**`, `https://*.example.com`",
    },
    Case {
        rule: "SUPABASE-EXPOSURE-SCHEMAS-1",
        name: "internal_schema",
        ext: "config.jsonc",
        allowed: "\"graphql_public\"]",
        fault: "\"graphql_public\", \"private\"]",
        named: "a schema of the project's own that was made to keep tables or helper functions away from the API, such as `private` or `internal`",
    },
    Case {
        rule: "SUPABASE-AUTH-ANON-SIGNIN-1",
        name: "anon_signin",
        ext: "sql",
        allowed: "as restrictive for insert to authenticated",
        fault: "create policy \"signed in users request payouts\"",
        named: "a payout or credit to the guest's own account still costs the owner money and is no such case",
    },
    Case {
        rule: "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
        name: "identity_documents_bucket",
        ext: "ts",
        allowed: "public: false",
        fault: "public: true",
        named: "that holds files meant only for certain people: invoices, contracts, identity or medical documents",
    },
];

/// A pair that holds no fault: the rule accepts the code of the `_other` file too, or that file alone
/// doesn't show enough to judge it. Neither file may be reported.
struct Silent {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_other.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the `_right` file has.
    allowed: &'static str,
    /// Code only the `_other` file has.
    other: &'static str,
    /// The words by which the rule leaves the `_other` file alone.
    accepted: &'static str,
    /// What the rule still reports beside it.
    still_a_fault: &'static str,
}

const SILENT: &[Silent] = &[
    // Nothing shows whether the schema was made for the API.
    Silent {
        rule: "SUPABASE-EXPOSURE-SCHEMAS-1",
        name: "exposed_schemas",
        ext: "config.jsonc",
        allowed: "\"graphql_public\"]",
        other: "\"billing\"]",
        accepted: "When neither the name nor the code shows what a schema is for, the answer is \"not determined\"",
        still_a_fault: "a schema of the project's own that was made to keep tables or helper functions away from the API, such as `private` or `internal`",
    },
    // A guest reaches only the drafts the guest made. Keeping guests out as well is a choice.
    Silent {
        rule: "SUPABASE-AUTH-ANON-SIGNIN-1",
        name: "guest_drafts",
        ext: "sql",
        allowed: "and (select (auth.jwt()->>'is_anonymous')::boolean) is false",
        other: "with check ((select auth.uid()) = user_id);",
        accepted: "a policy that limits everyone to their own rows (`(select auth.uid()) = user_id`), because a guest reaches only what the guest created",
        still_a_fault: "lets every signed-in user do something the app means for people with an account, and that doesn't check `is_anonymous`",
    },
    // Only the name of the bucket says what it holds.
    Silent {
        rule: "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
        name: "public_bucket",
        ext: "config.jsonc",
        allowed: "\"invoices\": { \"public\": false",
        other: "\"invoices\": { \"public\": true",
        accepted: "The name alone is no evidence in either direction",
        still_a_fault: "that holds files meant only for certain people: invoices, contracts, identity or medical documents",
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

#[tokio::test]
async fn each_pair_without_a_fault_is_accepted_and_its_rule_still_names_one() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for pair in SILENT {
        let rule = corpus.get_by_id(pair.rule).expect(pair.rule);
        for words in [pair.accepted, pair.still_a_fault] {
            assert!(
                judged_text(rule).contains(words),
                "{}: does not say `{words}`",
                pair.rule
            );
        }
        let right = read(&format!("{}_right.{}", pair.name, pair.ext));
        let other = read(&format!("{}_other.{}", pair.name, pair.ext));
        assert!(right.contains(pair.allowed), "{}: right", pair.name);
        assert!(!right.contains(pair.other), "{}: right", pair.name);
        assert!(other.contains(pair.other), "{}: other", pair.name);
        assert!(!other.contains(pair.allowed), "{}: other", pair.name);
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
    for pair in SILENT {
        wanted.push(format!("{}_right.{}", pair.name, pair.ext));
        wanted.push(format!("{}_other.{}", pair.name, pair.ext));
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
