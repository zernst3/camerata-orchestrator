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
            "a service to service call that authenticates with a secret key",
            "`withSupabase({ auth: 'user' })` or `withSupabase({ auth: 'secret' })`",
        ],
    );
    // `auth.uid()` is SQL: there is no such call in a handler.
    assert_never_says(&fix(&rule), &["auth.uid()"]);
    // Unsafe: a mode that checks nothing, a key every visitor has, no check at all.
    assert_says(
        &text,
        &[
            "`auth: 'none'` checks nothing",
            "`auth: 'publishable'` accepts a key that every visitor of the app has",
            "accepts requests from anyone on the internet with no check of any kind",
        ],
    );
    assert_says(&fault(&rule), &["only `withSupabase({ auth: 'none' })`"]);
    // The same wrapper with a list: the documented pair is correct, a list with an open mode is not.
    assert_says(
        &text,
        &[
            "`withSupabase({ auth: ['user', 'secret'] })` counts as well",
            "The wrapper takes the first mode that matches, so a list with `publishable` or `none` \
             in it lets in callers that `user` would refuse",
        ],
    );
    assert_never_says(&text, &["weakest"]);
}

/// Supabase keeps the owner in `owner_id`, which is text, and scopes an insert by folder.
#[tokio::test]
async fn storage_object_policy_accepts_the_documented_owner_checks() {
    let rule = rule("SUPABASE-STORAGE-OBJECT-POLICY-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &[
            "owner_id = (select auth.uid()::text)",
            "`(select auth.jwt()->>'sub') = owner_id` says the same",
            "with check (bucket_id = '<bucket>' and (storage.foldername(name))[1] = (select \
             auth.jwt()->>'sub'))",
            // Correct code written before the column was deprecated stays correct.
            "compares the older `owner` column with `auth.uid()` scopes to the owner too",
        ],
    );
    // The example a client copies names the current column.
    assert_never_says(&fix(&rule), &["owner = auth.uid()"]);
    // Correct: a folder of a team the caller belongs to.
    assert_says(
        &text,
        &["with the caller: their own id or a membership that the policy looks up for them"],
    );
    // Planted case: a policy that uses the accepted function and names nobody.
    //   create policy "uploads" on storage.objects for insert to anon
    //     with check (bucket_id = 'files' and (storage.foldername(name))[1] = 'uploads');
    let planted = "(storage.foldername(name))[1] = 'uploads'";
    assert_says(
        &text,
        &[
            &format!("A fixed folder name for `anon` or `public`, such as `{planted}`"),
            "names a place and not a person, so anyone can still write there",
        ],
    );
    assert_says(&fault(&rule), &["or with only a fixed folder name"]);
    // Unsafe: no condition, or no ownership for anon and public.
    assert_says(
        &text,
        &["They are not `USING (true)` / `WITH CHECK (true)`"],
    );
    assert_says(
        &fault(&rule),
        &["with no owner or per-user folder predicate"],
    );
}

/// An unset bucket limit falls back to the project wide one, and the settings file can declare
/// both limits.
#[tokio::test]
async fn upload_constraints_reads_the_settings_file_and_claims_no_unlimited_size() {
    let rule = rule("SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &[
            "the same two names under `storage.buckets.<name>` in `supabase/config.jsonc` or \
             `supabase/config.toml`",
            "A type pattern such as `image/*` counts as an allowlist",
        ],
    );
    assert_never_says(&text, &["unlimited size", "arbitrarily large"]);
    // The page that says what an unset list means.
    assert!(
        rule.sources.iter().any(|s| s
            .url
            .ends_with("storage-js/src/packages/StorageBucketApi.ts")),
        "{:?}",
        rule.sources
    );
    // Unsafe: nothing declared on the bucket, or only one half.
    assert_says(
        &text,
        &[
            "leaves only the project wide size limit and accepts any MIME type",
            "declaring one without the other leaves the matching half of the problem open",
        ],
    );
    assert_says(
        &fault(&rule),
        &["the bucket's `fileSizeLimit` and `allowedMimeTypes` are unset"],
    );
}

/// Supabase's lint 0002 recommends two fixes, and the second one reads `auth.users` itself.
#[tokio::test]
async fn users_exposed_accepts_the_security_invoker_view_and_still_names_the_leak() {
    let rule = rule("SUPABASE-AUTH-USERS-EXPOSED-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &[
            "A view created `with (security_invoker = on)` over `auth.users` is the second fix \
             Supabase recommends and is not a violation",
            "`grant select on auth.users to authenticated` that this setup needs is then not a \
             violation either",
        ],
    );
    assert_never_says(
        &text,
        &["Nothing in an API-exposed schema selects from `auth.users`"],
    );
    // Unsafe: the owner's privileges, no policy, a materialized view.
    assert_says(
        &text,
        &[
            "Without `security_invoker`, without that policy or in a materialized view, the same \
           read is a leak.",
        ],
    );
    assert_says(&fault(&rule), &["with its owner's privileges"]);
}

/// Supabase's lint 0016 is fixed by revoking select. A `security_invoker` view over a
/// materialized view filters nothing, because there is no row level security below it.
#[tokio::test]
async fn matview_accepts_a_revoked_select_and_not_an_invoker_view() {
    let rule = rule("SUPABASE-EXPOSURE-MATVIEW-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &[
            "closed to the API roles with `revoke select on <matview> from public, anon, \
           authenticated;`",
        ],
    );
    // Unsafe: readable by the API roles, or only wrapped in a view that filters nothing.
    assert_says(
        &text,
        &[
            "one reachable through PostgREST is either entirely readable by whatever role can \
             query it or not exposed at all",
            "A `security_invoker` view over it filters no rows",
        ],
    );
    assert_never_says(&fix(&rule), &["so RLS applies at that layer"]);
    // The advised function is unsafe without its own filter.
    assert_says(
        &text,
        &["Such a function without a filter returns every row to every caller"],
    );
    assert_says(&fix(&rule), &["pins its `search_path`"]);
}

/// Supabase documents a helper that reads the current state instead of the claim.
#[tokio::test]
async fn anon_signin_accepts_the_documented_helper_function() {
    let rule = rule("SUPABASE-AUTH-ANON-SIGNIN-1").await;
    let text = required(&rule);
    assert_says(
        &text,
        &[
            "`(select (auth.jwt()->>'is_anonymous')::boolean) is false`",
            "calling a helper such as `(select private.is_permanent_user())` that reads \
             `is_anonymous` from `auth.users` for the caller. Both forms are correct",
        ],
    );
    // Unsafe: neither form anywhere.
    assert_says(
        &fault(&rule),
        &["none of them reference `is_anonymous` or call a helper that does"],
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
            "A callable function rejects a caller whose request.auth is missing with an HttpsError \
             before",
            "An `authPolicy` option that is already there and decides who may call counts as a \
             check too",
            "Firebase has deprecated it, so new code checks `request.auth`",
        ],
    );
    assert_never_says(&fix(&rule), &["authPolicy", "isSignedIn"]);
    // Unsafe: the documented helper, on a function that takes the user from the input.
    assert_says(
        &text,
        &[
            "`isSignedIn()` lets in every signed in user, so a function that takes a user's id \
             from the input also compares it with `request.auth.uid`",
            "An App Check token shows that the request comes from the app and does not identify \
             the user",
        ],
    );
}

/// Projects set up today hold a secret key and may never name `service_role`.
#[tokio::test]
async fn service_role_bypass_covers_secret_keys_and_the_admin_client() {
    let rule = rule("SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1").await;
    let text = required(&rule);
    // Reported since this correction: the new names of the same power.
    assert_says(
        &text,
        &[
            "a secret key (`sb_secret_...`) or by the legacy service_role key",
            "`ctx.supabaseAdmin` from `@supabase/server` included",
        ],
    );
    assert_says(&fault(&rule), &["with no check of who is calling"]);
    // Correct: the handler checks the caller and the row first.
    assert_says(
        &text,
        &["confirm that user is entitled to the exact row or action requested"],
    );
}

/// Next.js 16 renamed `middleware.ts` to `proxy.ts`, the usual place for this check.
#[tokio::test]
async fn getsession_server_covers_the_next_proxy_file() {
    let rule = rule("SUPABASE-AUTH-GETSESSION-SERVER-1").await;
    let text = required(&rule);
    // Reported since this correction: the same call in `proxy.ts`.
    assert_says(
        &text,
        &[
            "`proxy.ts`, or `middleware.ts` before Next.js 16",
            "`getSession()` is not used for any authorization decision on the server",
        ],
    );
    // Correct: verified on the server, or read in the browser.
    assert_says(
        &text,
        &[
            "`getClaims()` (verifies the JWT signature, locally when the project uses asymmetric \
             signing keys and through the Auth server otherwise)",
            "Client-side `getSession()` is correct and unaffected",
        ],
    );
    // The advice says the same as the rule: the check is local only with asymmetric keys.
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
    // Reported since this correction: public in the settings file.
    assert_says(
        &text,
        &[
            "`public` set to true under `storage.buckets.<name>` in `supabase/config.jsonc` or \
             `supabase/config.toml`",
            "`public = true` in a `storage.buckets` insert or update",
        ],
    );
    // Correct: files meant for everyone.
    assert_says(
        &text,
        &[
            "Avatars, product photos and marketing assets are genuinely public and belong in a \
           public bucket",
        ],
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
            "a column privilege (`revoke select` on the table and `grant select (<columns>)` to \
             the subscribing role), a separate table or a Broadcast payload built by the server",
            "A column that some subscribers of a row must not see",
        ],
    );
    // Unsafe, and not reported before: only the client's own option.
    assert_says(
        &text,
        &[
            "The `select` option is chosen by the subscribing client. It keeps payloads small and \
           protects nothing",
        ],
    );
    assert_says(
        &fault(&rule),
        &["narrow it only with the client's own `select` option"],
    );
}

/// Without a token the call reads the stored session, which a server has not verified.
#[tokio::test]
async fn mfa_privileged_asks_for_the_verified_token_on_a_server() {
    let rule = rule("SUPABASE-AUTH-MFA-PRIVILEGED-1").await;
    let text = required(&rule);
    // Correct: the claim of a verified token.
    assert_says(
        &text,
        &[
            "`(select auth.jwt()->>'aal') = 'aal2'` in the RLS policy",
            "the `aal` claim returned by `getClaims()` or `getAuthenticatorAssuranceLevel(jwt)`",
        ],
    );
    // Unsafe, and not reported before: the call without a token in a handler.
    assert_says(
        &text,
        &["Called without a token, `getAuthenticatorAssuranceLevel()` reads the stored session"],
    );
    assert_says(
        &fault(&rule),
        &["no policy or handler checks the session's `aal` claim"],
    );
    // Unsafe: the right call, read at the field that only tells a factor is enrolled.
    assert_says(
        &text,
        &["`currentLevel`, not its `nextLevel`, which is `aal2` as soon as a factor is enrolled"],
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
    assert_says(
        &required(&rule),
        &[
            "It is never `file.name`, a multipart `originalname` or a raw query/body/form parameter",
            "Client-supplied path components are still rejected for `..`",
        ],
    );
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
    // Correct: a create rule may check the incoming document.
    assert_says(
        &required(&rule),
        &["A create rule may check the incoming document"],
    );
}

/// A star anywhere in the host part of a redirect pattern is reported, at the rule's own severity.
/// A star in the path is fine, and an exact origin or a local development URL stays silent. The
/// text no longer presents a host wildcard on a project-owned domain as acceptable. The reason is
/// only Supabase's own public recommendation to use the exact redirect URL in production.
#[tokio::test]
async fn redirect_allowlist_reports_any_wildcard_in_the_host() {
    let rule = rule("SUPABASE-AUTH-REDIRECT-ALLOWLIST-1").await;
    let required = required(&rule);
    assert_says(
        &required,
        &[
            "A `*` or `**` may appear only in the path, never in the host",
            "For preview deployments, use a separate Supabase project",
            "Supabase recommends the exact redirect URL for production",
        ],
    );
    // Planted: each star-in-host form is named as reported.
    let fault = fault(&rule);
    assert_says(
        &fault,
        &[
            "a bare `*`",
            "`https://*.ourapp.com`",
            "`https://*-<team>.vercel.app`",
            "`https://**--<site>.netlify.app`",
        ],
    );
    // Planted: an exact host, with and without a path star, and a local development URL, conform.
    let qualifies = flat(rule.qualifies().unwrap_or_default());
    assert_says(
        &qualifies,
        &[
            "`https://app.ourapp.com`",
            "`https://app.ourapp.com/**`",
            "`http://localhost:3000/**`",
            "a `*` or `**` in the host part",
        ],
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
