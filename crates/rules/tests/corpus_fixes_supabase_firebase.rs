//! Corrections of the Supabase and Firebase rules found by the quarterly review (#1221).
//!
//! These rules are read by the model, so the text it is sent is what decides a verdict. Each test
//! pins both sides of one correction: the correct code the publisher documents is named as
//! conforming, and the unsafe code beside it is still named as the fault. Sources and dates are in
//! `docs/corpus-reviews/2027-Q1/fixes/supabase.md`.

use camerata_rules::{corpus_path, load_corpus_lenient, Rule};

async fn rule(id: &str) -> Rule {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    let found = corpus.iter().find(|r| r.id.0 == id).cloned();
    found.unwrap_or_else(|| panic!("{id} is in the library"))
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of the option a project should follow: what the model is told the code must do.
fn required(rule: &Rule) -> String {
    let option = rule
        .options
        .iter()
        .find(|o| !o.violates)
        .expect("an option to follow");
    flat(&option.directive)
}

/// The text of the option that names the fault.
fn fault(rule: &Rule) -> String {
    let option = rule
        .options
        .iter()
        .find(|o| o.violates)
        .expect("an option that names the fault");
    flat(&format!("{} {}", option.label, option.directive))
}

fn fix(rule: &Rule) -> String {
    let option = rule
        .options
        .iter()
        .find(|o| !o.violates)
        .expect("an option to follow");
    flat(option.remediation.as_deref().unwrap_or_default())
}

fn assert_says(text: &str, phrases: &[&str]) {
    for phrase in phrases {
        assert!(text.contains(phrase), "missing `{phrase}` in: {text}");
    }
}

fn assert_never_says(text: &str, phrases: &[&str]) {
    for phrase in phrases {
        assert!(!text.contains(phrase), "still says `{phrase}`: {text}");
    }
}

/// The documented setup for service to service calls turns the platform check off and lets the
/// handler check a secret key.
#[tokio::test]
async fn edge_jwt_counts_the_documented_wrapper_and_not_its_empty_mode() {
    let rule = rule("SUPABASE-AUTH-EDGE-JWT-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &[
            "a comparison with a secret that only the caller knows",
            "with the mode `user`, `secret` or a named secret key, also as a list of these",
        ],
    );
    // `auth.uid()` is SQL: there is no such call in a handler.
    assert_never_says(&fix(&rule), &["auth.uid()"]);
    // Unsafe: a mode that checks nothing, a key every visitor has, no check at all.
    assert_says(
        &text,
        &[
            "`withSupabase({ auth: 'none' })` checks nothing",
            "the publishable key or the `anon` key is in every browser",
            "that anyone can call, because nothing in it checks who is calling",
        ],
    );
    assert_says(&fault(&rule), &["checks its caller in no other way"]);
    // A list with an open mode in it lets in everyone.
    assert_says(&text, &[
        "A list of modes with `none` or `publishable` in it, such as `auth: ['user', 'publishable']`, lets in everyone too, unless the function looks at `ctx.authMode` before it does private work",
    ]);
    assert_never_says(&text, &["weakest"]);
}

/// Supabase keeps the owner in `owner_id`, which is text, and scopes an insert by folder.
#[tokio::test]
async fn storage_object_policy_accepts_the_documented_owner_checks() {
    let rule = rule("SUPABASE-STORAGE-OBJECT-POLICY-1").await;
    let text = required(&rule);
    // Correct code written before the `owner` column was deprecated stays correct, and so does a
    // folder of a team the caller belongs to.
    assert_says(&text, &[
        "a comparison of `owner_id` or the older `owner` column with `auth.uid()` or the `sub` claim",
        "a comparison of the folder with the caller's id or with a membership that the policy looks up",
    ]);
    // The example a client copies names the current column.
    assert_says(&fix(&rule), &[
        "owner_id = (select auth.uid()::text)",
        "with check (bucket_id = '<bucket>' and (storage.foldername(name))[1] = (select auth.jwt()->>'sub'))",
    ]);
    assert_never_says(&fix(&rule), &["owner = auth.uid()"]);
    // Planted case: a policy that uses the accepted function and names nobody.
    //   create policy "uploads" on storage.objects for insert to anon
    //     with check (bucket_id = 'files' and (storage.foldername(name))[1] = 'uploads');
    assert_says(&text, &[
        "doesn't tie the file to the caller (`true`, only `bucket_id = '...'` or a fixed folder name)",
        "People without an account can then do what the policy covers",
    ]);
    assert_says(&fault(&rule), &[
        "covers a whole bucket or a fixed folder, although its files belong to single users or teams or people without an account shouldn't write there",
    ]);
}

/// A bucket without a size limit falls back to the project wide one, and the settings file can declare
/// both limits.
#[tokio::test]
async fn upload_constraints_reads_the_settings_file_and_claims_no_unlimited_size() {
    let rule = rule("SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &["`storage.buckets.<name>` in the settings file), a pattern such as `image/*` included"],
    );
    assert_never_says(&text, &["unlimited size", "arbitrarily large"]);
    // The page that says which limit holds for a bucket without one of its own.
    assert!(
        rule.sources
            .iter()
            .any(|s| s.url.ends_with("/storage/uploads/file-limits")),
        "{:?}",
        rule.sources
    );
    // One of the two limits is enough, because Supabase calls both additional settings.
    assert_says(&text, &["a bucket with both limits or with one of them"]);
    // Unsafe: nothing declared on the bucket.
    assert_says(
        &text,
        &["any kind of file up to the project's own size limit"],
    );
    assert_says(
        &fault(&rule),
        &["with neither a size limit nor a list of types"],
    );
}

/// Supabase's lint 0002 recommends two fixes, and the second one reads `auth.users` itself.
#[tokio::test]
async fn users_exposed_accepts_the_security_invoker_view_and_still_names_the_leak() {
    let rule = rule("SUPABASE-AUTH-USERS-EXPOSED-1").await;
    let text = required(&rule);
    assert_says(&text, &[
        "a view `with (security_invoker = on)` with a policy that limits each user to their own row, together with the `grant select` that it needs",
    ]);
    assert_never_says(
        &text,
        &["Nothing in an API-exposed schema selects from `auth.users`"],
    );
    // Unsafe: the owner's rights, an open policy, a materialized view.
    assert_says(&text, &[
        "An ordinary view does that because it reads with its owner's rights, a materialized view because it can't have Row Level Security",
        "when a policy on `auth.users` opens more than the caller's own row",
    ]);
    assert_says(
        &fault(&rule),
        &["reads auth.users with its owner's rights and returns other accounts"],
    );
}

/// Supabase's lint 0016 is fixed by revoking select. A `security_invoker` view over a
/// materialized view filters nothing, because there is no row level security below it.
#[tokio::test]
async fn matview_accepts_a_revoked_select_and_not_an_invoker_view() {
    let rule = rule("SUPABASE-EXPOSURE-MATVIEW-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &["`revoke select on <matview> from public, anon, authenticated;`"],
    );
    // Unsafe: readable by the API roles, or only wrapped in a view or a function that filters nothing.
    assert_says(&text, &[
        "a role that can select from it sees every row",
        "A `security_invoker` view over it filters no rows, and neither does a function without a condition on the caller",
    ]);
    assert_never_says(&fix(&rule), &["so RLS applies at that layer"]);
    // The advised view reads with its owner's rights, so it filters by the caller and is closed to
    // everyone else.
    assert_says(
        &fix(&rule),
        &[
            "from <matview> where user_id = (select auth.uid());",
            "with `revoke all` on that view from `public`, `anon` and `authenticated`",
            "Don't set `security_invoker` on this view",
        ],
    );
}

/// Supabase documents a helper that reads the current state instead of the claim.
#[tokio::test]
async fn anon_signin_accepts_the_documented_helper_function() {
    let rule = rule("SUPABASE-AUTH-ANON-SIGNIN-1").await;
    let text = required(&rule);
    // Both forms are correct.
    assert_says(
        &text,
        &[
            "`(select (auth.jwt()->>'is_anonymous')::boolean) is false`",
            "a helper function that reads `is_anonymous` from `auth.users`",
        ],
    );
    // Unsafe: neither form, or one that another policy goes around.
    assert_says(&text, &[
        "A check in a normal, permissive policy doesn't help when another policy lets the guest in",
    ]);
    assert_says(
        &fault(&rule),
        &["meant for registered users, without a check of `is_anonymous`"],
    );
}

/// The option of a callable counts as a check of the caller, and only of what it asks.
#[tokio::test]
async fn firebase_functions_auth_counts_a_policy_for_what_it_asks() {
    let rule = rule("FIREBASE-FUNCTIONS-AUTH-1").await;
    let text = required(&rule);
    // Correct: a policy that already decides. It is accepted and never advised, because Firebase
    // has deprecated the option.
    assert_says(
        &text,
        &[
            "a callable function that refuses when `request.auth`",
            "an `authPolicy` that decides who may call, although Firebase has deprecated it",
        ],
    );
    assert_never_says(&fix(&rule), &["authPolicy", "isSignedIn"]);
    // Unsafe: any signed in user passes, on a function that takes the user from the input.
    assert_says(&text, &[
        "reads or changes one user's private data by an id from the input and neither compares that id with the signed in user nor checks a role that may act for others",
        "An App Check token shows which app is calling and not which user",
    ]);
}

/// Projects set up today hold a secret key and may never name `service_role`.
#[tokio::test]
async fn service_role_bypass_covers_secret_keys_and_the_admin_client() {
    let rule = rule("SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1").await;
    let text = required(&rule);
    // Reported: every name of the same power.
    assert_says(&text, &[
        "A client with a Supabase secret key (`sb_secret_...`, the old `service_role` key, `ctx.supabaseAdmin`)",
    ]);
    assert_says(
        &fault(&rule),
        &["doesn't check whether this caller may do that"],
    );
    // Correct: the handler checks the caller and the row first.
    assert_says(
        &text,
        &[
            "a user from a checked token together with a query limited to that user",
            "when the handler looks up that this user belongs to it before it goes on",
        ],
    );
}

/// Next.js 16 renamed `middleware.ts` to `proxy.ts`, the usual place for this check.
#[tokio::test]
async fn getsession_server_covers_the_next_proxy_file() {
    let rule = rule("SUPABASE-AUTH-GETSESSION-SERVER-1").await;
    let text = required(&rule);
    // Reported: the same call in the proxy.
    assert_says(&text, &[
        "The fault is a decision on the server that rests on `getSession()`",
        "This covers route handlers, server actions, server components, loaders, the proxy or middleware",
    ]);
    // Correct: verified on the server, or read in the browser.
    assert_says(
        &text,
        &[
            "`getClaims()`, which checks the signature, or `getUser()`, which asks the Auth server",
            "`getSession()` in code that runs in the browser",
        ],
    );
    // The check is local only with asymmetric keys, so no advice calls it local.
    for option in &rule.options {
        let advice = flat(option.remediation.as_deref().unwrap_or_default());
        assert_never_says(&advice, &["(local signature verification"]);
    }
}

/// A bucket can be made public in the settings file as well as in SQL and in code.
#[tokio::test]
async fn public_bucket_reads_the_settings_file_too() {
    let rule = rule("SUPABASE-STORAGE-PUBLIC-BUCKET-1").await;
    let text = required(&rule);
    // Reported: public in the settings file, in SQL and in code, with private files in it.
    assert_says(&text, &[
        "(`public` set to `true` in `storage.buckets`, `createBucket(name, { public: true })`, `updateBucket` or `storage.buckets.<name>` in `supabase/config.toml` or `supabase/config.jsonc`) that holds files meant only for certain people",
    ]);
    // Correct: files meant for everyone.
    assert_says(
        &text,
        &["a public bucket for profile pictures, logos, product photos, blog pictures"],
    );
}

/// `select` is chosen by the subscriber, so it does not withhold a column from anyone.
#[tokio::test]
async fn realtime_payload_needs_a_limit_on_the_server() {
    let rule = rule("SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1").await;
    let text = required(&rule);
    // Correct: the server withholds the column.
    assert_says(
        &text,
        &[
            "a payload built from named fields",
            "a field withheld by a column right or kept in another table",
        ],
    );
    assert_says(
        &fix(&rule),
        &["(`revoke select` on the table, then `grant select (<columns>)`)"],
    );
    // Unsafe: only the client's own option.
    assert_says(&text, &[
        "neither does the subscription's `select` option, because each client chooses it for itself",
    ]);
    assert_says(
        &fault(&rule),
        &["at most the subscriber's own code or its `select` option leaves the field out"],
    );
}

/// Without a token the call reads the stored session, which a server has not verified.
#[tokio::test]
async fn mfa_privileged_asks_for_the_verified_token_on_a_server() {
    let rule = rule("SUPABASE-AUTH-MFA-PRIVILEGED-1").await;
    let text = required(&rule);
    // Correct: the claim of a verified token.
    assert_says(&text, &[
        "a restrictive policy with `(select auth.jwt()->>'aal') = 'aal2'`",
        "the `aal` claim from `getClaims()` or from `getAuthenticatorAssuranceLevel(jwt)` with the request's token",
    ]);
    // Unsafe: the call without a token in a handler.
    assert_says(&text, &[
        "neither does `getAuthenticatorAssuranceLevel()` without a token on the server, because it reads the cookie without checking it",
    ]);
    assert_says(
        &fault(&rule),
        &["an admin or payment action accepts a session that has only passed the password"],
    );
    // Unsafe: the right call, read at the field that only tells a factor is enrolled.
    assert_says(
        &text,
        &["`nextLevel` only says that a factor is set up; `currentLevel` counts"],
    );
}

/// No publisher describes `../` in an object key as path traversal, so the label is gone. What is
/// reported stays the same.
#[tokio::test]
async fn key_sanitization_carries_no_path_traversal_label_and_reports_the_same() {
    let rule = rule("SUPABASE-STORAGE-KEY-SANITIZATION-1").await;
    assert!(
        !rule.sources.iter().any(|s| s.url.contains("cwe.mitre.org")),
        "{:?}",
        rule.sources
    );
    assert_says(&required(&rule), &[
        "to a path that comes from the request and doesn't check that the place belongs to the caller",
        "`me/../other/a.png` to `other/a.png`",
        "files of several users are stored under the client's filename alone",
        "Stripping `../` from the name doesn't change that",
    ]);
    assert_says(&fault(&rule), &[
        "The client's filename, with or without `../` stripped, is the whole name of the stored file in a place that several users share",
    ]);
}

/// One Firebase example prints the unsafe form, so the rule says why it is a fault all the same.
#[tokio::test]
async fn firebase_ownership_says_why_a_printed_example_is_still_a_fault() {
    let rule = rule("FIREBASE-RULES-OWNERSHIP-1").await;
    let option = rule
        .options
        .iter()
        .find(|o| o.violates)
        .expect("an option that names the fault");
    assert_says(
        &flat(&option.why),
        &["One example in Firebase's guide to insecure rules prints this form"],
    );
    // Unsafe: an update that trusts the incoming owner.
    assert_says(&required(&rule), &[
        "whose only check of the caller compares `request.auth.uid` to a field of the incoming document",
    ]);
    // Correct: a create rule may check the incoming document.
    assert_says(
        &required(&rule),
        &["a create rule that checks the incoming document, because no stored one exists yet"],
    );
}

/// A star in the host part of a redirect pattern is a serious fault, also on a domain of the
/// project's own. A star in the path alone is a small one, and none on the host of `site_url`. An
/// exact address or a local development URL stays silent. Supabase recommends the exact address in
/// production.
#[tokio::test]
async fn redirect_allowlist_reports_any_wildcard_in_the_host() {
    let rule = rule("SEC-SIGNIN-RETURN-ADDRESS-EXACT-1").await;
    let required = required(&rule);
    // Planted: each star-in-host form is named as reported.
    assert_says(
        &required,
        &[
            "The fault is a pattern in the list of the live app",
            "`*`, `https://*`, `https://*.vercel.app/**`, `https://*.example.com`",
            "`https://*-<team>.vercel.app/**` and `https://**--<site>.netlify.app/**` are high too",
        ],
    );
    // An open path on an exact host is a small fault.
    assert_says(
        &required,
        &["It is low when the host is exact and only the path is open"],
    );
    // Planted: exact addresses and a local development URL conform.
    assert_says(&required, &[
        "any number of full addresses",
        "in Supabase an open path with the same scheme, host and port as `site_url`, because Supabase already accepts every path there",
        "patterns for `localhost` or `127.0.0.1`",
        "patterns in a project, a tenant or a client that only serves previews or tests",
    ]);
    let fault = fault(&rule);
    assert_says(&fault, &["holds a pattern"]);
    let qualifies = flat(rule.qualifies().unwrap_or_default());
    assert_says(
        &qualifies,
        &["Not a fault: full addresses, patterns for `localhost`"],
    );
    assert_says(
        &fix(&rule),
        &["Previews get a project or a client of their own at the login service"],
    );
    assert!(
        rule.sources.iter().any(|s| s
            .title
            .contains("the exact path is recommended in production")),
        "{:?}",
        rule.sources
    );
    // The old advice to scope a wildcard to a project-owned host is gone.
    let whole = format!("{required} {fault} {qualifies} {}", fix(&rule));
    assert_never_says(
        &whole,
        &[
            "preview.ourapp.com",
            "preview.yourapp.com",
            "own DNS",
            "DNS the project controls",
            "DNS can create",
        ],
    );
}
