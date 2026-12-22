# Quarterly review 2027-Q1: fixes for Supabase and Firebase

Areas: `supabase` and `firebase` of `crates/rules/principles/` (story #1221), with #1638. Every source
below was opened again on the day named.

How the fixes are tested:

- Most of these rules are judged by a model that reads the rule text. No paid model call was made, so
  for them the tests are checks on the text: `crates/rules/tests/corpus_fixes_supabase_firebase.rs`
  pins, for each rule of wave 2, the words that name the correct code as conforming and the words that
  still name the unsafe code. Each test was seen failing on the old text first. This shows what the
  model is told. It does not show what it answers.
- #1638 and `FIREBASE-FUNCTIONS-AUTH-1` have a check in code. Both were changed failing test first,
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

## Fixed

### Wave 1: the settings file (#1638)

| No. | Rule | Before | After | Source | Opened | Does it change what is reported |
|---|---|---|---|---|---|---|
| 1 | SUPABASE-RLS-ENABLED-1 and every check that asks which schemas the API exposes (#1638) | The exposed schemas are read from `supabase/config.toml` only; without that file, or with a broken one, the default list is assumed and nothing is said. | They are read from `config.jsonc`, `config.json` or `config.toml`, a JSON file first as the Supabase command line tool does. Settings that cannot be read are named under "Not checked", and a table outside `public` with no row level security is then held for confirmation. | https://supabase.com/docs/guides/local-development/cli/config-formats<br>https://supabase.com/changelog | 2026-12-22 | 2, a real problem is now reported |
| 2 | SUPABASE-AUTH-REDIRECT-ALLOWLIST-1 (#1638) | Sent only with `config.toml`. | Sent with all three settings files. The text names both formats, nothing else changed. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |
| 3 | SUPABASE-AUTH-SESSION-LIFETIME-1 (#1638, see also wave 3) | Sent only with `config.toml`. | Sent with all three settings files. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |
| 4 | SUPABASE-EXPOSURE-SCHEMAS-1 (#1638, see also wave 3) | Sent only with `config.toml`. | Sent with all three settings files. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |
| 5 | SUPABASE-AUTH-EDGE-JWT-1, SUPABASE-AUTH-ANON-SIGNIN-1, SUPABASE-AUTH-EMAIL-CONFIRMATION-1, SUPABASE-AUTH-PASSWORD-POLICY-1, SUPABASE-EXPOSURE-MATVIEW-1, SUPABASE-RLS-DISABLED-NOT-RESTORED-1 (#1638) | The text names `supabase/config.toml` as the only settings file. | The text names `supabase/config.jsonc` or `supabase/config.toml`. The model now also sees the first one, because the file walk reads it. | https://supabase.com/docs/guides/local-development/cli/config-formats | 2026-12-22 | 2, a real problem is now reported |

End of wave 1: 10 rules, one commit.

## Choices for the owner (not built)

| No. | Question | Recommendation | Why |
|---|---|---|---|
| 1 | SUPABASE-AUTH-REDIRECT-ALLOWLIST-1: is `https://*-<team-slug>.vercel.app/**` or `https://**--<site>.netlify.app/**` a high finding? | Hold a pattern that contains the team or site name for confirmation ("for previews, not for production"). Keep high for a bare `*` and for a whole shared domain. Most urgent of this list. | Supabase prints both patterns in its own guide (https://supabase.com/docs/guides/auth/redirect-urls), so a client who followed it gets a high finding today. It stays a choice because it makes a security rule catch less. |
| 2 | SUPABASE-AUTH-PASSWORD-POLICY-1: which minimum length, and is a missing character mix a finding? | Keep 8 as the floor for now, drop the finding for a missing character mix and advise 15 where no second factor is required. | Supabase says 8 or more. The OWASP and NIST guidance named in the review asks for 15 without a second factor and no character rules. The settings reference does not list `minimum_password_length` or `password_requirements`. |
| 3 | SUPABASE-RLS-NO-POLICY-1: is a table that is locked for everyone a finding? | Low, held for confirmation, silent when a server client uses the table. | Supabase rates its lint INFO, and a table used only by the server is correct this way. |
| 4 | SUPABASE-RLS-POLICY-DISABLED-1 and SUPABASE-RLS-DISABLED-NOT-RESTORED-1: critical everywhere? | Critical in a schema the API exposes, medium elsewhere. | The API does not reach other schemas. |
| 5 | SUPABASE-RLS-ENABLED-1: critical when the migrations revoke every grant of `anon` and `authenticated`? | Hold it for confirmation at medium in that case. | Without a grant the API cannot read the table. It stays a choice because an always-on check would catch less. |
| 6 | Is the schema `public` always exposed, even when `api.schemas` leaves it out? | Follow the setting. | Our check adds `public` in every case. A project that removed it gets critical findings for tables the API does not serve. Same reason as above for a choice. |
| 7 | Severity floors above the publisher's level: SUPABASE-FUNC-SEARCH-PATH-1, SUPABASE-EXPOSURE-MATVIEW-1 (both WARN at Supabase, high here), SUPABASE-AUTH-ANON-SIGNIN-1 (INFO, high here), SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1, SUPABASE-STORAGE-PUBLIC-BUCKET-1, SUPABASE-STORAGE-KEY-SANITIZATION-1 | Medium floor for all but SUPABASE-FUNC-SEARCH-PATH-1. | A missing bucket limit still has the project wide limit behind it, an avatar bucket is meant to be public, and a repeated file name is refused by default. |
| 8 | SUPABASE-STORAGE-KEY-SANITIZATION-1: keep CWE-22 (path traversal)? | Remove it here and keep it for files written to a disk. | No Supabase page describes `../` in an object key as traversal. The text no longer claims it. |
| 9 | SUPABASE-AUTH-SESSION-LIFETIME-1: does the high floor cover a long `jwt_expiry`? | Hold a long expiry for confirmation, high only for rotation switched off. | The rule says the expiry is only held, but its fault text and its floor cover both. |
| 10 | FIREBASE-RULES-OWNERSHIP-1: keep high although one Firebase example prints the pattern? | Yes, and say so in the finding. | The incoming document is whatever the caller sends, and two other Firebase examples show the safe form. |
| 11 | SUPABASE-RLS-PERMISSIVE-TRUE-1: report `1 = 1` as well? | Yes, as a new part of the check. | Supabase lint 0024 reports it. |
| 12 | Read every `.jsonc` file? | No, only `config.jsonc` in a `supabase` folder, as built. | Every file read is billed. |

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
| SUPABASE-AUTH-PASSWORD-POLICY-1, SUPABASE-RLS-NO-POLICY-1, SUPABASE-RLS-POLICY-DISABLED-1, FIREBASE-RULES-OWNERSHIP-1 | Only choices are open, see above. |

Address that could not be reached from here: `top10.owasp.org` (refused by the network rules). The same
text was read in the publisher's own repository.
