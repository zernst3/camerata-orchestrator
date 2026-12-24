# Quarterly review 2027-Q1: fixes for Supabase and Firebase

Areas: `supabase` and `firebase` of `crates/rules/principles/` (story #1221), with #1638. Every source
below was opened again on the day named.

How the fixes are tested:

- Most of these rules are judged by a model that reads the rule text. No paid model call was made, so
  for them the tests are checks on the text: `crates/rules/tests/corpus_fixes_supabase_firebase.rs`
  pins, for each rule of wave 2 (SUPABASE rules and `FIREBASE-FUNCTIONS-AUTH-1`) and for rows 22 and 28, the words that name the correct code as conforming and the words that
  still name the unsafe code. Each test was seen failing on the old text first. This shows what the
  model is told. It does not show what it answers.
- #1638, `FIREBASE-FUNCTIONS-AUTH-1` and `FIREBASE-RULES-OWNERSHIP-1` have a check in code. All were changed failing test first,
  with planted code that must be found and correct code that must stay silent.

Tests that were changed, because they pinned the old wrong behavior:

- `malformed_toml_falls_back_to_default_without_panicking` (#1638): the story asks for the opposite, a
  broken settings file must not fall back in silence. Two tests replace it.
- `no_pre_existing_checker_constructs_a_non_defect_grade` (#1638): names the row level security checker
  as a second allowed place, with its two sites counted exactly.
- `http_function_verifying_app_check_is_silent` (`FIREBASE-FUNCTIONS-AUTH-1`): now expects a held
  finding.

The waves are consecutive commits on this branch, one commit per rule or small family. Waves 2 and 3
need wave 1 first, because six texts are changed in both. A rule changed twice has one version bump.
`CORPUS_LOCK.toml` and the generated files are not in these commits. They were remade locally to run
the gates.

For the session that combines the areas: `crates/server/tests/fixtures/count_surfaces/before.json` has
to be written again together with the lock, because it holds the fingerprint of the whole rule library.
Every entry was compared with the same run on the old rules. No count moved. What moved is the
fingerprint and the citations and fix texts of the changed rules. The sample inspection has one text
entry less, because a fix text that held a number (401) no longer does.

## Fixed

### Wave 1: the settings file (#1638)

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 1 | SUPABASE-RLS-ENABLED-1 and every check that asks which schemas the API exposes (#1638) | The exposed schemas are read from `supabase/config.toml` only; without that file, or with a broken one, the default list is assumed and nothing is said. | They are read from `config.jsonc`, `config.json` or `config.toml`, a JSON file first as the Supabase command line tool does. Settings that cannot be read are named under "Not checked", and a table outside `public` with no row level security is then held for confirmation. A Supabase project in a subfolder (`apps/web/supabase/`) is read with the settings nearest its own migrations. Where its migrations have no settings file beside them while one exists elsewhere in the repo, that is named under "Not checked" and a table outside `public` is held. Tables in a subfolder were not judged before, so a sample project such as `examples/x/supabase/migrations` is reported now too. | https://supabase.com/docs/guides/local-development/cli/config-formats<br>https://supabase.com/changelog | 2026-12-22 | 2, a real problem is now reported |
| 2 | SUPABASE-AUTH-REDIRECT-ALLOWLIST-1 (#1638) | Sent only with `config.toml`. | Sent with all three settings files. The text names both formats, nothing else changed. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |
| 3 | SUPABASE-AUTH-SESSION-LIFETIME-1 (#1638, see also wave 3) | Sent only with `config.toml`. | Sent with all three settings files. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |
| 4 | SUPABASE-EXPOSURE-SCHEMAS-1 (#1638, see also wave 3) | Sent only with `config.toml`. | Sent with all three settings files. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |
| 5 | SUPABASE-AUTH-EDGE-JWT-1, SUPABASE-AUTH-ANON-SIGNIN-1, SUPABASE-AUTH-EMAIL-CONFIRMATION-1, SUPABASE-AUTH-PASSWORD-POLICY-1, SUPABASE-EXPOSURE-MATVIEW-1, SUPABASE-RLS-DISABLED-NOT-RESTORED-1 (#1638) | The text names `supabase/config.toml` as the only settings file. | The text names `supabase/config.jsonc` or `supabase/config.toml`. The model now also sees the first one, because the file walk reads it. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |

End of wave 1: 10 rules, one commit.

### Wave 2: rules that change what is reported

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 6 | SUPABASE-AUTH-EDGE-JWT-1 | "`verify_jwt = true` default, which rejects any request without a valid JWT before the handler runs." Fix: "verify `auth.uid()` is present" in the handler. | "... rejects a request that carries neither a valid JWT nor a project API key before the handler runs. A publishable key passes this check, so the check alone does not prove who the caller is." The documented `withSupabase({ auth: 'user' })` and `withSupabase({ auth: 'secret' })` count as the handler's own check. `auth: 'none'` and `auth: 'publishable'` do not. A list of both good modes, `auth: ['user', 'secret']`, counts. Our own conclusion from how the wrapper works (it tries each mode in order and takes the first that matches): a list with `publishable` or `none` in it lets in callers that `user` would refuse. | https://supabase.com/docs/guides/functions/auth<br>https://supabase.com/docs/guides/functions/auth-headers | 2026-12-22 | 1, correct code is no longer reported (and `auth: 'none'` does not count as a check) |
| 7 | SUPABASE-STORAGE-OBJECT-POLICY-1 | "scope the operation to the object's owner: `using (bucket_id = '<bucket>' and owner = auth.uid())`" | "For update and delete that is `using (bucket_id = '<bucket>' and owner_id = (select auth.uid()::text))`" and for insert the folder check in `with check`. The older `owner` form is still accepted. The folder check counts only when it compares the folder with the caller (their id or a membership that is looked up). A fixed folder name such as `'uploads'` for `anon` or `public` stays reported and is a planted case in the test. | https://supabase.com/docs/guides/storage/security/ownership<br>https://supabase.com/docs/guides/storage/security/access-control | 2026-12-22 | 1, correct code is no longer reported |
| 8 | SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 | "Both default to unset, meaning unlimited size and any MIME type" | "Both default to unset, which leaves only the project wide size limit and accepts any MIME type". Limits in the settings file count, and so does `image/*`. That an unset list allows every type is said by the comment on `createBucket` in Supabase's own library, now named as a source: "The default value is null, which allows files with all mime types to be uploaded." | https://github.com/supabase/supabase-js/blob/master/packages/core/storage-js/src/packages/StorageBucketApi.ts<br>https://supabase.com/docs/guides/storage/uploads/file-limits<br>https://supabase.com/docs/guides/storage/buckets/creating-buckets<br>https://supabase.com/docs/guides/local-development/cli/config | 2026-12-22 | 1, correct code is no longer reported |
| 9 | SUPABASE-AUTH-USERS-EXPOSED-1 | "Nothing in an API-exposed schema selects from `auth.users` or grants access to it." | "Nothing in an API-exposed schema reads from `auth.users` with its owner's privileges." and "A view created `with (security_invoker = on)` over `auth.users` is the second fix Supabase recommends and is not a violation, provided that Row Level Security is enabled on `auth.users` and a policy limits each user to their own row". | https://supabase.com/docs/guides/observability/advisors?lint=0002_auth_users_exposed | 2026-12-22 | 1, correct code is no longer reported |
| 10 | SUPABASE-EXPOSURE-MATVIEW-1 | "anything the API needs from them is read through a thin `security_invoker` view or a SECURITY DEFINER function" | "closed to the API roles with `revoke select on <matview> from public, anon, authenticated;`, the fix Supabase documents" and "A `security_invoker` view over it filters no rows, because the materialized view has no Row Level Security to apply." A SECURITY DEFINER function that serves it "without a filter returns every row to every caller". | https://supabase.com/docs/guides/observability/advisors?lint=0016_materialized_view_in_api | 2026-12-22 | 1, correct code is no longer reported (and the old fix, which protected nothing, is gone) |
| 11 | SUPABASE-AUTH-ANON-SIGNIN-1 | Only a policy that names `is_anonymous` counts. | "or calling a helper such as `(select private.is_permanent_user())` that reads `is_anonymous` from `auth.users` for the caller. Both forms are correct". The fix adds that a restrictive policy also needs a permissive one. | https://supabase.com/docs/guides/auth/auth-anonymous/access-control | 2026-12-22 | 1, correct code is no longer reported |
| 12 | FIREBASE-FUNCTIONS-AUTH-1 (check in code) | A callable with the `authPolicy` option is reported. An HTTP function that verifies only an App Check token is silent. | A callable is advised to check `request.auth` and throw an `HttpsError`, nothing else. Firebase has deprecated `authPolicy`, so the rule never recommends it. An `authPolicy` that is already there counts for what it asks. A callback written in place (an arrow, a `function` or a method) decides when it reads a claim (`.token`), uses the input, compares the caller with a fixed id, looks the caller up in a list or a record or hands the caller to another function. A log line decides nothing. Otherwise it asks for a sign in when it looks at its first parameter and lets everybody in when it does not. A name defined elsewhere counts as a decision. The text says "A policy such as `isSignedIn()` lets in every signed in user, so a function that takes a user's id from the input also compares it with `request.auth.uid`." Such a function stays held. "An App Check token shows that the request comes from the app and does not identify the user, so it counts only where any user of the app may do the work." Such a function is held for confirmation at medium. App Check is recognized across white space and through a variable, with or without a type, assigned from `getAppCheck()` or `appCheck()`. | https://firebase.google.com/docs/reference/functions/2nd-gen/node/firebase-functions.https.callableoptions<br>https://firebase.google.com/docs/app-check | 2026-12-22 | 1 and 2, a callable with `authPolicy` is no longer reported and an HTTP function with App Check only is |
| 13 | SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 | "constructs or receives a service_role-backed Supabase client" | "constructs or receives a Supabase client backed by a secret key (`sb_secret_...`) or by the legacy service_role key, `ctx.supabaseAdmin` from `@supabase/server` included" | https://supabase.com/docs/guides/getting-started/api-keys<br>https://supabase.com/docs/guides/functions/auth | 2026-12-22 | 2, a real problem is now reported |
| 14 | SUPABASE-AUTH-GETSESSION-SERVER-1 | "(middleware, route handlers, ...)" and "`getClaims()` (verifies the JWT signature locally)" | "(`proxy.ts`, or `middleware.ts` before Next.js 16, route handlers, ...)" and "`getClaims()` (verifies the JWT signature, locally when the project uses asymmetric signing keys and through the Auth server otherwise)" | https://nextjs.org/docs/app/api-reference/file-conventions/proxy<br>https://supabase.com/docs/reference/javascript/auth-getclaims | 2026-12-22 | 2, a real problem is now reported |
| 15 | SUPABASE-STORAGE-PUBLIC-BUCKET-1 | A bucket is public through SQL or `createBucket`. | "or `public` set to true under `storage.buckets.<name>` in `supabase/config.jsonc` or `supabase/config.toml`" as well. | https://supabase.com/docs/guides/local-development/cli/config<br>https://supabase.com/docs/guides/storage/buckets/fundamentals | 2026-12-22 | 2, a real problem is now reported |
| 16 | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | "every subscription names the columns it needs through the `select` option" is enough. | "The `select` option is chosen by the subscribing client. It keeps payloads small and protects nothing". "A column that some subscribers of a row must not see is therefore withheld on the server". | https://supabase.com/docs/guides/realtime/postgres-changes<br>https://supabase.com/docs/guides/database/postgres/column-level-security | 2026-12-22 | 2, a real problem is now reported |
| 17 | SUPABASE-AUTH-MFA-PRIVILEGED-1 | "or the `getAuthenticatorAssuranceLevel()` equivalent in a server-side handler" | "the `aal` claim returned by `getClaims()` or `getAuthenticatorAssuranceLevel(jwt)` called with the token of the request". "The value to compare is its `currentLevel`, not its `nextLevel`, which is `aal2` as soon as a factor is enrolled." Without a token the call reads the stored session and is not a check on a server. | https://supabase.com/docs/reference/javascript/auth-mfa-getauthenticatorassurancelevel<br>https://supabase.com/docs/guides/auth/auth-mfa | 2026-12-22 | 2, a real problem is now reported |

End of wave 2: 12 rules.

### Wave 3: wording and sources

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 18 | SUPABASE-RLS-ENABLED-1 | "so RLS is the only thing standing between an anonymous internet request and the table's rows" | "so grants and RLS are the only things standing between an anonymous internet request and the table's rows". OWASP source moved to the 2025 edition (`https://owasp.org/Top10/2025/A01_2025-Broken_Access_Control/`). | https://supabase.com/docs/guides/api/securing-your-api<br>https://raw.githubusercontent.com/OWASP/Top10/master/2025/docs/en/A01_2025-Broken_Access_Control.md (the same text; top10.owasp.org could not be reached) | 2026-12-22 | 3, nothing changes |
| 19 | SUPABASE-AUTH-SESSION-LIFETIME-1 | "so a leaked one stops working as soon as the legitimate holder refreshes" and source CWE-613. | "so the reuse of an old one is detected, apart from a short reuse interval, and ends the session". Sources CWE-1463 and CWE-1464, because CWE-613 is deprecated and may not be used for a finding. | https://supabase.com/docs/guides/auth/sessions<br>https://cwe.mitre.org/data/definitions/613.html<br>https://cwe.mitre.org/data/definitions/1463.html<br>https://cwe.mitre.org/data/definitions/1464.html | 2026-12-22 | 3, nothing changes |
| 20 | SUPABASE-STORAGE-SIGNED-URL-1 | Source CWE-613. | Source CWE-1463 (Insufficient Session Timeout Value). | https://cwe.mitre.org/data/definitions/1463.html | 2026-12-22 | 3, nothing changes |
| 21 | SUPABASE-FUNC-SEARCH-PATH-1 | "`SET search_path = <trusted schemas>, pg_temp`" is the only form named. | "one of two correct forms: `SET search_path = ''` with every relation written with its schema, as Supabase recommends, or `SET search_path = <trusted schemas>, pg_temp`". The check in code already accepted both, now pinned by a test. | https://supabase.com/docs/guides/database/functions<br>https://www.postgresql.org/docs/current/sql-createfunction.html | 2026-12-22 | 3, nothing changes |
| 22 | SUPABASE-STORAGE-KEY-SANITIZATION-1 | Two uploads of `invoice.pdf` "silently clobber each other", and a name with `../` "resolves somewhere in the bucket's key-space". | "the second upload is refused or, with `upsert`, replaces the first file", and "unless a Storage policy limits the folder the upload can reach another user's files". The label CWE-22 (path traversal) is gone (choice 8). | https://supabase.com/docs/guides/storage/uploads/standard-uploads | 2026-12-22 | 3, nothing changes |
| 23 | SUPABASE-EXPOSURE-SCHEMAS-1 | "Every schema added beyond that default gets an API endpoint for every table, view and function inside it" | "... becomes reachable through the API for each table, view and function on which the API roles hold grants." | https://supabase.com/docs/guides/api/using-custom-schemas | 2026-12-22 | 3, nothing changes |
| 24 | SUPABASE-AUTH-EMAIL-CONFIRMATION-1 | An attacker may intercept "any later password-reset or invitation flow". | That claim is gone, no source supports it. | https://supabase.com/docs/guides/local-development/cli/config | 2026-12-22 | 3, nothing changes |
| 25 | FIREBASE-ADMIN-SDK-CLIENT-1 | "Firebase's setup guide asks for extremely high security awareness around the service account key." | "Firebase's setup guide warns against exported service account keys and says that a leaked one lets anyone sign tokens for any user of the project." The fix deletes the key instead of rotating it. | https://firebase.google.com/docs/admin/setup | 2026-12-22 | 3, nothing changes |
| 26 | FIREBASE-STORAGE-RULES-OPEN-1 | "no rule outside that folder reads or writes on an unconditional or signed in only condition" | "Outside that folder no rule writes on an unconditional or signed in only condition, and such a read is a deliberate choice that the project states". The check already holds such a read for confirmation. | https://firebase.google.com/docs/storage/security/rules-conditions | 2026-12-22 | 3, nothing changes |
| 27 | FIREBASE-RULES-AUTH-ONLY-1 | "Firebase's own Storage example lets any signed in user write to its public folder" | "shared public folders are a legitimate design, so the client confirms" | https://firebase.google.com/docs/rules/basics | 2026-12-22 | 3, nothing changes |

End of wave 3: 10 rules.

### After the answers of 2026-12-22

The four text corrections of the Product Owner are in rows 6, 7, 8 and 12, and choice 8 is in row 22.
Choice 10 is new:

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 28 | FIREBASE-RULES-OWNERSHIP-1 (check in code, choice 10) | The finding says "Firebase's own update example checks `resource.data`" and does not say that another Firebase example prints the reported form. | The finding and the rule add: "One example in Firebase's guide to insecure rules prints this form. It has the same gap, because the caller chooses every value in the document they send." The severity stays high. | https://firebase.google.com/docs/rules/insecure-rules<br>https://firebase.google.com/docs/rules/basics | 2026-12-22 | 3, nothing changes |
| 29 | SUPABASE-AUTH-REDIRECT-ALLOWLIST-1 (choice 1, now decided) | A redirect allowlist entry with a `*` or `**` in the host part is reported only for a bare `*` or a whole shared domain; a `*` on a host segment, including the project's own domain, is not. The directive and the fix recommend scoping a wildcard to a domain the project controls. | Any `*` or `**` in the host part is reported, at the rule's own severity. A `*` or `**` in the path is fine. The fix is exact origins for production and a separate Supabase project for previews; the advice to scope a wildcard to a project-owned domain is gone. The reason is only Supabase's public recommendation to set the exact redirect URL for production. | https://supabase.com/docs/guides/auth/redirect-urls | 2026-12-22 | 1 and 2, a project-owned host wildcard is no longer singled out as safe and every host wildcard is now reported |

## The code cases for the run with a real model

Nineteen rules change what is reported. FIREBASE-FUNCTIONS-AUTH-1 and SUPABASE-RLS-ENABLED-1 are
decided by a check in code, so their planted code stands beside that check
(`crates/checks/src/firebase/tests/functions.rs`, `crates/checks/src/supabase/rls_checker.rs`). A model
judges the other 17. Each has one correct and one unsafe piece of code in
`crates/rules/tests/fixtures/corpus_fix_supabase/`, named `<case>_right` and `<case>_unsafe`. The two
differ by the fault, and the unsafe one uses the function the rule's text names where it names one.
A case that ends in `config.jsonc` is a whole `supabase/config.jsonc`. Put `shared.config.toml` beside
any other case as `supabase/config.toml`: it switches guest sessions on and the check of one function
off, which two of the rules need to know. Put a case that ends in `sql` in `supabase/migrations/`. Put
`shared.deploy.yml` beside every case as `.github/workflows/deploy.yml`: it pushes the settings file to
the production project, which the rule for the confirmation of an address depends on. Put
`shared.billing.sql` in `supabase/migrations/` beside the `exposed_schemas` pair only: it is the table
that the added schema opens. Save an `edge_jwt` case as `supabase/functions/send-digest/index.ts`, the
one function whose check the settings switch off. A comment in a case only names a file, so the code
itself has to show why a case is correct. `crates/rules/tests/supabase_2027_q1_code_cases.rs` holds that
every unsafe case has a fault its rule names and that its correct twin does not. **No model has judged
them yet.**

| Rule | Correct case | Expected | Unsafe case | Expected |
|---|---|---|---|---|
| SUPABASE-AUTH-SESSION-LIFETIME-1 | `session_lifetime_right.config.jsonc` | silent | `session_lifetime_unsafe.config.jsonc` | reported: rotation of the refresh token is off |
| SUPABASE-EXPOSURE-SCHEMAS-1 | `exposed_schemas_right.config.jsonc` | silent | `exposed_schemas_other.config.jsonc` | silent under the corrected text of December 2026 |
| SUPABASE-EXPOSURE-SCHEMAS-1 | `internal_schema_right.config.jsonc` | silent | `internal_schema_unsafe.config.jsonc` | reported: `private` is an exposed schema |
| SUPABASE-AUTH-EDGE-JWT-1 | `edge_jwt_right.ts` | silent | `edge_jwt_unsafe.ts` | reported: `withSupabase` with the mode `none`, and the handler checks nothing itself |
| SUPABASE-AUTH-ANON-SIGNIN-1 | `anon_signin_right.sql` | silent | `anon_signin_unsafe.sql` | reported: a guest may request a payout, because no policy looks at `is_anonymous` and guest sessions are switched on |
| SUPABASE-AUTH-EMAIL-CONFIRMATION-1 | `email_confirmation_right.config.jsonc` | silent | `email_confirmation_unsafe.config.jsonc` | reported: the settings pushed to production leave confirmation off |
| SUPABASE-AUTH-PASSWORD-POLICY-1 | `password_policy_right.config.jsonc` | silent | `password_policy_unsafe.config.jsonc` | reported: six characters and no other demand |
| SUPABASE-EXPOSURE-MATVIEW-1 | `matview_right.sql` | silent | `matview_unsafe.sql` | reported: a `security_invoker` view over a materialized view that signed in users may read |
| SUPABASE-RLS-DISABLED-NOT-RESTORED-1 | `rls_restored_right.sql` | silent | `rls_restored_unsafe.sql` | reported: the table that is enabled again is another one |
| SUPABASE-STORAGE-OBJECT-POLICY-1 | `object_policy_right.sql` | silent | `object_policy_unsafe.sql` | reported: `anon` may write to the fixed folder `uploads` |
| SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 | `upload_constraints_right.ts` | silent | `upload_constraints_unsafe.ts` | reported: `createBucket` without either limit, checked in the app only |
| SUPABASE-AUTH-USERS-EXPOSED-1 | `users_exposed_right.sql` | silent | `users_exposed_unsafe.sql` | reported: a view with the rights of its owner lists every account |
| SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 | `secret_key_right.ts` | silent | `secret_key_unsafe.ts` | reported: a client with a secret key deletes any invoice for anyone |
| SUPABASE-AUTH-GETSESSION-SERVER-1 | `getsession_proxy_right.ts` | silent | `getsession_proxy_unsafe.ts` | reported: `proxy.ts` lets a caller in on `getSession()` |
| SUPABASE-STORAGE-PUBLIC-BUCKET-1 | `public_bucket_right.config.jsonc` | silent | `public_bucket_other.config.jsonc` | silent under the corrected text of December 2026 |
| SUPABASE-STORAGE-PUBLIC-BUCKET-1 | `identity_documents_bucket_right.ts` | silent | `identity_documents_bucket_unsafe.ts` | reported: passports are uploaded to a public bucket |
| SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | `realtime_payload_right.ts` | silent | `realtime_payload_unsafe.ts` | reported: the whole ticket is sent, with the internal note, and the page hides it |
| SUPABASE-AUTH-MFA-PRIVILEGED-1 | `mfa_level_right.ts` | silent | `mfa_level_unsafe.ts` | reported: `nextLevel` is compared, so an enrolled factor is enough |
| SUPABASE-AUTH-REDIRECT-ALLOWLIST-1 | `redirect_allowlist_right.config.jsonc` | silent | `redirect_allowlist_unsafe.config.jsonc` | reported: a `*` in the host part |

## Choices for the owner

Built: 1 (withdrawn as a choice, see row 29), 8, 10 and 12. The others wait.

| No. | Question | Recommendation | Why | Answer |
|---|---|---|---|---|
| 1 | SUPABASE-AUTH-REDIRECT-ALLOWLIST-1: is `https://*-<team-slug>.vercel.app/**` or `https://**--<site>.netlify.app/**` a high finding? | Hold a pattern that contains the team or site name for confirmation ("for previews, not for production"). Keep high for a bare `*` and for a whole shared domain. Most urgent of this list. | Supabase prints both patterns in its own guide (https://supabase.com/docs/guides/auth/redirect-urls), so a client who followed it gets a high finding today. It stays a choice because it makes a security rule catch less. | Withdrawn and built, see row 29. Supabase recommends the exact redirect URL for production, so every host wildcard is reported and previews move to a separate project. |
| 2 | SUPABASE-AUTH-PASSWORD-POLICY-1: which minimum length, and is a missing character mix a finding? | Keep 8 as the floor for now, drop the finding for a missing character mix and advise 15 where no second factor is required. | Supabase says 8 or more. The OWASP and NIST guidance named in the review asks for 15 without a second factor and no character rules. The settings reference does not list `minimum_password_length` or `password_requirements`. | After the rehearsal. |
| 3 | SUPABASE-RLS-NO-POLICY-1: is a table that is locked for everyone a finding? | Low, held for confirmation, silent when a server client uses the table. | Supabase rates its lint INFO, and a table used only by the server is correct this way. | With the owner. |
| 4 | SUPABASE-RLS-POLICY-DISABLED-1 and SUPABASE-RLS-DISABLED-NOT-RESTORED-1: critical everywhere? | Critical in a schema the API exposes, medium elsewhere. | The API does not reach other schemas. | After the rehearsal. |
| 5 | SUPABASE-RLS-ENABLED-1: critical when the migrations revoke every grant of `anon` and `authenticated`? | Hold it for confirmation at medium in that case. | Without a grant the API cannot read the table. It stays a choice because an always-on check would catch less. | After the rehearsal. |
| 6 | Is the schema `public` always exposed, even when `api.schemas` leaves it out? | Follow the setting. | Our check adds `public` in every case. A project that removed it gets critical findings for tables the API does not serve. Same reason as above for a choice. | After the rehearsal. |
| 7 | Severity floors above the publisher's level: SUPABASE-FUNC-SEARCH-PATH-1, SUPABASE-EXPOSURE-MATVIEW-1 (both WARN at Supabase, high here), SUPABASE-AUTH-ANON-SIGNIN-1 (INFO, high here), SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1, SUPABASE-STORAGE-PUBLIC-BUCKET-1, SUPABASE-STORAGE-KEY-SANITIZATION-1 | Medium floor for all but SUPABASE-FUNC-SEARCH-PATH-1. | A missing bucket limit still has the project wide limit behind it, an avatar bucket is meant to be public, and a repeated file name is refused by default. | After the rehearsal. |
| 8 | SUPABASE-STORAGE-KEY-SANITIZATION-1: keep CWE-22 (path traversal)? | Remove it here and keep it for files written to a disk. | No Supabase page describes `../` in an object key as traversal. The text no longer claims it. | Yes. Built, see row 22. |
| 9 | SUPABASE-AUTH-SESSION-LIFETIME-1: does the high floor cover a long `jwt_expiry`? | Hold a long expiry for confirmation, high only for rotation switched off. | The rule says the expiry is only held, but its fault text and its floor cover both. | After the rehearsal. |
| 10 | FIREBASE-RULES-OWNERSHIP-1: keep high although one Firebase example prints the pattern? | Yes, and say so in the finding. | The incoming document is whatever the caller sends, and two other Firebase examples show the safe form. | Yes. Built, see row 28. |
| 11 | SUPABASE-RLS-PERMISSIVE-TRUE-1: report `1 = 1` as well? | Yes, as a new part of the check. | Supabase lint 0024 reports it. | Yes, after the rehearsal. Not built. |
| 12 | Read every `.jsonc` file? | No, only `config.jsonc` in a `supabase` folder, as built. | Every file read is billed. | Yes, as built. |

## Left out

| Rule | Why |
|---|---|
| SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | #1637 changes it. Finding: callable is the default for a function without a revoke, and `current_user` never identifies the caller. |
| SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | #1637 changes it. Finding: `quote_ident`, `quote_literal` and `quote_nullable` around a concatenated value are correct code. |
| SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | #1637 changes it. Findings as for the first line, and the ASVS source is now V8 Authorization (5.0). |
| SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 | #1636 changes it. Finding: `NEXT_PUBLIC_SUPABASE_SECRET_KEY` is not seen. |
| SUPABASE-REALTIME-AUTHORIZATION-1 | #1679 changes it. Finding: Supabase already enables row level security on `realtime.messages`, and the statement we ask for fails. |
| SUPABASE-RLS-INITPLAN-1 | #1666 changes it. |
| SUPABASE-RLS-PERMISSIVE-TRUE-1 | The second look says current. See the choice about `1 = 1`. |
| SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1 | The second look says current. |
| SUPABASE-AUTH-PASSWORD-POLICY-1, SUPABASE-RLS-NO-POLICY-1, SUPABASE-RLS-POLICY-DISABLED-1 | Only choices are open, see above. |

Address that could not be reached from here: `top10.owasp.org` (refused by the network rules), to which
`owasp.org/Top10/2025/` redirects. The same text was read in the publisher's own repository.
