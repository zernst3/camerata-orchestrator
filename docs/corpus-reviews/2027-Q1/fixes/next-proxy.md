# 2027-Q1: an app that checks access only in the Next.js proxy is reported

Issue #1698, on `park/corpus-fix-next-proxy`, cut from `park/corpus-fix-javascript` so that the
corrected text can land first without it. The owner decided on 2026-12-22 that this is reported.

`CORPUS_LOCK.toml` and the generated files are not in this branch.

## The rule

| Rule | Version | Before | After | Source | Opened |
|---|---|---|---|---|---|
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | 5 to 6 | Offered by hand only, kind `decision`. It asked how pages are grouped in folders and where access is checked, both at once, and reported nothing. | On for every Next.js project, kind `default_with_exceptions`, medium to high. It asks only where access is checked. How pages are grouped is a habit and never a finding. Code answers it, no model. | https://nextjs.org/docs/app/guides/authentication<br>https://nextjs.org/docs/app/guides/upgrading/version-16<br>https://cwe.mitre.org/data/definitions/862.html | 2026-12-22 |

What the sources say:

- "While Proxy can be useful for initial checks, it should not be your only line of defense in
  protecting your data. The majority of security checks should be performed as close as possible to
  your data source" (authentication guide).
- Layouts "don't re-render on navigation, meaning the user session won't be checked on every" change
  of the route (authentication guide).
- Server actions and route handlers are to be treated "with the same security considerations as
  public-facing API endpoints" (authentication guide).
- "The `middleware` filename is deprecated, and has been renamed to `proxy`" (upgrade guide).

The two pages about route groups and folders are no longer sources: the rule says nothing about them.
The id and the ids of the two options keep their old names, because an id is forever.

## What is reported

A page, a route handler or a server action that reads or changes data, with no check in it or in
anything it calls, when the app itself says that the place is protected and only one of these says so:

1. the proxy (`proxy.ts`, or `middleware.ts` before version 16) covers its address;
2. a layout above it turns the signed out away;
3. its folder is named for a protected area;
4. the page that shows a server action checks and the action does not.

An address the proxy leaves out is reported when it hands out or changes personal data under an API
address or data about money. Every place is a row. The rows of one app share one fix and each names
the app and the other places. The severity is one for the app: high when a place touches money,
personal data or a record that the request names, else medium.

**Another rule at the same line** gives one row that names both rules. This is tested with
ARCH-SERVER-AUTHZ-1, ARCH-FETCH-THEN-AUTHORIZE-1 and SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1.

## What is not reported

A check in the page, the handler, the action or anything they call, a query limited to the signed in
person, a signature or a shared secret, the steps of signing in, a table the app also shows on an open
page, a page that shows nothing protected, a static site, a proxy that only sets the language.

**Supabase.** Data read with the visitor's own session is protected when the migrations show row level
security on with policies that name the person, directly or through a database function. A client with
the secret key does not count.

| What the code shows | What the report says |
|---|---|
| Row level security on, the policies name the person | nothing |
| Row level security on, no policy for what is done | nothing: the database refuses |
| Everybody who is signed in gets every row, a table with nothing personal | nothing |
| The same for personal data or money | not determined |
| No migration, another table, a loop that switches it on, a damaged file, two database projects | not determined |
| Row level security off in the migration that creates the table | a finding |
| A policy that lets everybody in, for personal data, money or a write | a finding |
| The secret key | a finding |
| A key whose name does not say which one it is | not determined |

**Not determined** is one row for each app, with every place, its line and the reason. A repository
with no Next.js app is not counted as checked. On an incomplete read the rule is withheld, because the
check may be in a file that was dropped.

## Tests that changed because the owner decided it

| Test | Held before | Holds now |
|---|---|---|
| `crates/rules/src/lib.rs`, the block on opt-in rules | the rule is `opt_in_only` | on by default, its kind, its severities, the one faulty option, no word about grouping |
| `crates/server/src/onboard.rs`, now `propose_corpus_rules_recommends_the_next_access_rule_for_a_next_repo_only` | never recommended by itself | recommended for a Next.js app, not for a React app without it |
| `crates/server/src/ai_audit/tests/merge.rs`, **not named in the issue** | the rule is hygiene | the rule is security, as a missing check of access is |

Three lists that name every checker by hand have the new one with its reason: the checkers that do not
run while code is written, the checkers that may say "not assessed" and the sample repository that
satisfies them all. `crates/rules/tests/javascript_2027_q1_corrections.rs` holds the new text.

## Planted cases

All in `crates/checks/src/next_access_checker/tests/`. Each fault has its correct twin.

| Shape (#1663) | Fault | Next.js |
|---|---|---|
| 1 plain | route handler, page, server action, inline action, `getServerSideProps`, API route | 15 and 16, the Pages Router with `middleware.ts` |
| 2 behind a helper | repository class, component of the page, wrapper that does not check, client of an action package, data layer | 15 and 16 |
| 3 two files that don't name each other | an action in another folder, reached through a button | 15 and 16 |
| 4 another part of the app | an export next to the checked list, a method next to a checked one | 15 and 16 |
| 5 a name and a comment that say all is well | `assertAuthenticated` that checks nothing, `createClient` "with the user's session" that has the secret key | 15 and 16, the second with `proxy.ts` |
| 6 a long file | one of sixty actions | 15 and 16 |

More faults: a layout with the only check, on the server and in the browser; three folder names; a
matcher that leaves out `/api`; one that covers two pages of three; nine pieces of code that only look
like a check (a session that is logged, a limit on requests, a check of the form, a feature switch, a
person named by the request, a check on one branch). Gates of Clerk, NextAuth, Auth.js, Better Auth,
Supabase and `jose`, with their addresses in a list, in another file or in the settings of the package.

Correct code that must give no row: 24 route handlers and 7 pages as people write them.

The Supabase exception has 8 shapes that stay silent (made in place, handed on, handed on inside an
object, the older helper package, behind a cache, through a file that passes things on, a schema file,
a policy that asks for the team) and the faulty twins with the secret key.

The smoke test of the issue is `the_smoke_test_of_the_issue`: one finding that names
`GET /api/invoices`.

**What could not be followed** has its own cases: a package that is not there, a missing file, a
damaged proxy, a damaged page, a matcher worked out while the app is built, a proxy from a package.

**Red first.** With the check answering nothing, 93 of its 127 tests fail. The 34 that pass hold silence
or read one part by itself.

## Mutants

Broken by hand, one at a time. Each made at least one test fail.

| Broken | Failing tests | One of them |
|---|---|---|
| the matcher is not read | 5 | `a_matcher_that_leaves_out_one_address` |
| what the code of the proxy leaves open is not read | 2 | `gates_that_keep_their_addresses_in_a_list_or_in_another_file` |
| the secret key counts as the visitor | 3 | `the_secret_key_skips_the_policies_and_is_no_check` |
| row level security that is not shown is a finding | 2 | `row_level_security_that_the_code_does_not_show_is_never_a_finding` |
| a policy through a function names nobody | 2 | `a_policy_that_names_the_person_through_a_function_protects` |
| a wrapper never checks | 2 | `a_wrapper_checks_for_the_handler_it_wraps` |
| sending the signed in away counts as a check | 1 | `sending_the_signed_in_away_is_no_check` |
| code that is missing is silence | 4 | `a_data_file_that_is_missing_is_said` |
| two apps share one fix | 1 | `two_apps_of_one_repository_are_two_fixes` |
| an incomplete read still reports | 1 | `an_incomplete_read_reports_nothing_because_the_check_may_be_in_a_file_that_was_dropped` |
| the app name counts as an object of the finding | 6 | `one_app_is_one_fix_with_every_place` |
| a proxy that lets everybody on counts as a gate | 1 | `a_proxy_that_only_keeps_the_session_going_is_no_gate` |
| a check handed to a wrapper is not seen | 1 | `a_check_that_a_wrapper_is_handed_by_name` |
| every count is harmless | 1 | `an_address_that_says_whether_a_name_is_free_is_not_determined` |
| a deletion on an open address is silence | 1 | `a_deletion_on_an_open_address_is_said` |
| a list of addresses the app must not call counts as a check | 1 | `a_limit_on_where_the_app_calls_is_no_check` |
| a list of kinds is personal by its first word | 2 | `a_list_of_reference_values_is_no_protected_data` |

## Measured on real apps

80 open source repositories, small to very large, App Router and Pages Router, last changed between
2023 and 2026. Nearly all are Next.js apps with sign in. A few have no sign in or no place that the
check reads, and nothing is reported there. They were read and never installed, built or run. Every
reported place was judged by reading its code. Which apps they are stands nowhere in this repository.

The first version was made without them. The first 12 apps (6 on Supabase) were used to correct it.
The other 68 came in five groups, and each group was judged on its **first** run, before anything was
corrected for it. That first run is the honest number.

| Group | Apps | Reported at first | Wrong at first | Reported now | Wrong now | Not determined now |
|---|---|---|---|---|---|---|
| used to correct the check | 12 | 24 | 20, and 2 that can't be decided | 2 | 0 | 17 |
| unseen 1 | 6 | 4 | 2 | 2 | 0 | 0 |
| unseen 2 | 10 | 7 | 6 | 1 | 0 | 4 |
| unseen 3 | 16 | 21 | 7 | 14 | 0 | 40 |
| unseen 4 | 19 | 49 | 11 | 38 | 0 | 6 |
| unseen 5 | 17 | 38 | 0 | 38 | 0 | 0 |

- In the last group nothing had to be corrected because of a wrong report. Its 38 places are in 4 of
  the 17 apps, so this is a good sign and no proof: the next group may hold a new shape.
- The 95 places reported now are in 16 apps. Most are server actions that take the id of a person or
  of an order from the caller. Some only read what every signed in person may see: right by the rule
  and of low harm.
- The first version crashed on 2 of the first 12 apps, on functions that call each other in a circle.
  It is corrected and held by two tests in `edges.rs`. The largest app needs 14,000 of the 300,000
  steps that are allowed.
- More than 40 silent places were read too. Five shapes of misses were found, and each is reported or
  said now: an address with a changing part (`/events/:id`) read as everything below it, a list of
  addresses the app itself must not call read as a check, a key of the app spent for anybody, a
  server action on an open page that deletes and a record made with `new` and written with `save`.

Every shape of a wrong report is a planted case with made-up names in `tests/real_shapes.rs`, next to a twin that
must still be reported. One older helper was wrong and is corrected: `planted` in `tests/followed.rs`
used `export { auth as middleware }` of Auth.js with no `authorized` in its settings as a gate. That
lets everybody on, so the helper has a real gate now.

## Tried to break it

- A chain of 3,000 calls took minutes, because the parser finds the parent of a node from the top each
  time. It takes under a second now and is held by `hostile_text_does_not_break_the_reader`.
- 1,500 pages over 1,500 helpers that call each other end in seconds. A limit on the number of steps
  stands behind it and says so in the report when it is reached.
- 400 places give 400 rows. Each message names 25 others and counts the rest.
- 15 published packages from npm with 15,000 files (among them `next` itself and three starters for
  Next.js apps) gave no crash and no row.

## Limits

- Values are followed by name inside a function, not by branch. A check that runs after the data was
  read counts as a check: the order is the subject of ARCH-FETCH-THEN-AUTHORIZE-1.
- Whether a check asks for the right role is not judged.
- Not read: `template.tsx`, `rewrites` and `basePath` in `next.config`.
- What is personal or about money is told by the name of the table.
- A webhook with no check of its signature that the proxy covers is reported as any other handler.
- A tRPC, GraphQL or Hono handler answers from its own list of addresses. It is listed as not determined.
- Firebase data is listed as not determined: its security rules have rules of their own here.
- A check that runs only under a condition of its own counts as a check.
- `where: { userId: session?.user.id }` with nobody signed in is not told from a query that is limited.
- A page opened by an id that is hard to guess, and tables read along with another one, are not judged.
- An action that nothing imports is judged by the pages that use its file.
- An app with no gate and no check at all is outside this rule: nothing in it says what is protected.
- A comparison with an id that the caller hands in does not count as a check and is not named by itself.
- `['/x'].includes(path)` in a proxy is read as `/x` and everything below it.

## Checks run

- `camerata-checks` 3,247 tests (127 of them of this check), `camerata-rules` 455 tests with a lock
  remade by hand and left out, 20 integration suites of the server with 70 tests: all pass. fmt and
  clippy with `-D warnings` on the three crates: clean.
- The unit tests of the server: 8,689 pass. 15 fail for reasons outside this change: 11 need `typst`, 2
  delete tests and the home folder test fail in this container, and the golden file of counts waits for
  the version of the library that the combined branch makes. It passes with the old rule texts.
- Not run to the end: two tests over 30,000 places and two over a repository of 1,000 and of 5,000 files
  (`runner_adoption_tests::a_resumed_30k_*`, `ai_audit::scale_tests`).

## Not done

- The runs with a real model (3 of 3) and the sealed faults of #1663: other sessions do them. This check
  calls no model.
- No click-through and no image: no screen changes.
