# Round 3 of the rule changes: proposals

December 28, 2026. Nothing here is in the library yet. Each changed text waits as a patch in `round-3/library/` and each new
test case in `round-3/cases/`. The four changes to the engine are commits of their own on this branch. For each a patch in
`round-3/leave-out/` takes it out again.

## For the owner

| Point | Rule | What changes | More or less strict | Recommendation |
| --- | --- | --- | --- | --- |
| 1 | PYTHON-NO-BLOCKING-IO-ASYNC-1 | A call through the Supabase client to the app's database is medium, no longer medium or high | Severity down | Yes |
| 1 | SQL-DB-NPLUSONE-1 | Such a call in a loop counts as a query in a loop | Catches more | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | Anybody can list sensitive files in a public bucket: critical in place of medium | Severity up | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | People without an account can read a private bucket: named as a fault, high or critical | Catches more | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | Others can read files that aren't sensitive: high, where the text gave no severity | Severity up | Yes |
| 3 | Engine, commit 3dd5d2f50 | A redirect that also takes over an account keeps its rating | Severity up | Yes |
| 3 | Engine, commit da6fa8201 | "Takes over any account" raises a rating as "take over any account" does today | Severity up | Yes |
| 4 | Engine, commit 41e620128 | A rule of the customer's own keeps the severity that its text names for a redirect | Severity up or down, as the customer wrote | Yes |
| 5 | SUPABASE-REALTIME-AUTHORIZATION-1 | Who is online on a public channel: medium, and high with contact data or where being there is private | Severity up | Yes |
| 6 | SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 | The highest severity is high, as its text says | Severity down | Yes |
| 6 | Engine, commit 20b6a4ae1 | "Without authentication" no longer lifts a plain redirect to high | Severity down | Your decision, I lean to yes |
| 7 | SUPABASE-REALTIME-AUTHORIZATION-1 | The gap for the topic | Wording only | Yes |
| 7 | SQL-DB-INDEX-1 | The two gaps for the table and its column | Wording only | Yes |
| 7 | SQL-ENUM-TEXT-CONSTRAINT-1 | The gaps for the table and its column, with an example of the check | Wording only | Yes |
| 7 | SQL-INVARIANTS-CONSTRAINTS-1 | The same | Wording only | Yes |
| 7 | SQL-PRIVILEGED-WRITE-AUDIT-1 | The gap for the action | Wording only | Yes |
| 7 | SQL-SOFT-DELETE-PARTIAL-INDEX-1 | The gaps in two commands become an example | Wording only | Yes |
| 7 | SQL-TIMESTAMPTZ-1 | The gaps in one command become an example | Wording only | Yes |
| 7 | SUPABASE-AUTH-MFA-PRIVILEGED-1 | The gap for the action | Wording only | Yes |
| 7 | SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | The gaps in two commands become an example | Wording only | Yes |
| 7 | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | The gap for the types of the parameters. The function's name stays, because the check fills it in | Wording only | Yes |
| 7 | SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | The gaps in two commands become an example | Wording only | Yes |
| 7 | SUPABASE-FUNC-SEARCH-PATH-1 | As in the rule on dynamic SQL | Wording only | Yes |
| 7 | SUPABASE-STORAGE-SIGNED-URL-1 | The gaps for the column and the bucket | Wording only | Yes |
| 7 | SUPABASE-EXPOSURE-MATVIEW-1 | The gaps for the view, with an example in the commands | Wording only | Yes |
| 7 | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | Seven gaps, with an example in the commands | Wording only | Yes |
| 7 | ARCH-APP-DATABASE-AGREE-1 | The gap in one command becomes an example | Wording only | Yes |
| 7 | ARCH-SERVER-AUTHZ-1 | The gap in one command becomes an example | Wording only | Yes |
| 7 | CICD-PIN-THIRD-PARTY-ACTIONS-1 | The gaps in one command become an example | Wording only | Yes |
| 7 | PROC-STORY-DOCS-1 | The gaps in two file names become words | Wording only | Yes |
| 7 | TESTING-DOC-EXAMPLES-RUN-1 | The gap in one command becomes an example | Wording only | Yes |
| 7 | SEC-NO-END-OF-LIFE-RUNTIME-1 | Nothing: the check always fills its gap | None | Leave it |
| 7 | SEC-NO-KNOWN-VULNERABLE-RUNTIME-1 | The same | None | Leave it |

**Look at three of them first:**

1. **The redirect on an open route (point 6).** It narrows a decision you made earlier. Without a yes, take commit 20b6a4ae1 out with
   `round-3/leave-out/point-6-open-route.patch`.
2. **The maximum for return addresses (point 6).** It takes critical away. The text names nothing above high.
3. **The Supabase client in Python (point 1).** It takes high away where the client has its long default time limit.

## How to read the details

- "Before" and "After" are the exact sentences. Both are printed from the patches.
- The cases are samples for `camerata prove-rule`. Each has a faulty and a correct version of a small app and a second place
  that looks alike and is correct.
- **No paid run was made.** The cases passed the free check of their shape. Whether the AI finds the faults and rates them
  as the new texts say is still open. That is the third of the four steps.
- Every page named here was read on December 28, 2026.

## Point 1: the Supabase client in Python

### PYTHON-NO-BLOCKING-IO-ASYNC-1

version 9 to 10. **Severity down.**

- In what the rule says
  - Before: Otherwise it is medium, also for an ordinary database query.
  - After: Otherwise it is medium, also for an ordinary database query, and a call through the Supabase client to the app's own database counts as a database query.

**Why.** The text lists the synchronous Supabase client under the database calls, which are medium. The same call goes over
HTTP to another service without a short time limit, which is high. One fault had two severities.

**What it changes for a finding.** It is reported as before. It is always medium, where the AI could choose high until now.
Calls to Supabase Auth, Storage or an Edge Function aren't calls to the database. They stay calls to an outside service.

**What speaks against it.** The client waits up to 120 seconds by default. When the database hangs, the server hangs with
it. The text already calls every ordinary database query medium, also with a driver that has no time limit at all, so I
follow the text.

**Checked.**

- The synchronous client sends each query with a blocking `execute()`, and its default time limit is 120 seconds:
  [request builder](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/_sync/request_builder.py)
  and [constants](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/constants.py) of
  supabase-py. I read the branch `v2`, which the released version 2.34.3 belongs to. The branch `main` is an early version 3.
- **Not confirmed in the documentation:** the page on creating the client in Python gave an error (404), so both facts come
  from the source code only.

**Case.** `donation-kept-in-supabase`: medium. A route in FastAPI writes one row through the client. The route beside it does
the same in a normal function, which is correct.

### SQL-DB-NPLUSONE-1

version 9 to 10. **Catches more.**

- In what the rule says
  - Before: (nothing)
  - After: A call through the Supabase client to the app's own database counts as a database query.

The sentence stands before "One loop is one problem."

**Why.** The list of correct code holds "a loop over calls to another service that takes one item at a time". A model can put
the Supabase client there, because it speaks HTTP. The same call was then a database query in one rule and none in the other.

**What it changes for a finding.** A loop with one call through the client for each row is reported at medium, or at low for
ten rows or fewer, as for any other query. Until now it could be passed over.

**Checked.** The client reads many rows with one call through `in_()`:
[base request builder](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/base_request_builder.py).

**Case.** `givers-read-through-supabase`: medium. The page reads the giver of each offer with a call of its own. The loop
beside it calls a parcel service that takes one parcel at a time, which is correct.

## Point 2: files in Supabase Storage

### SUPABASE-STORAGE-OBJECT-POLICY-1

version 11 to 12. The three sentences belong together and come in one patch.

- In the short text for the first look
  - Before: The fault is a policy that lets anyone without an account write, a policy that lets every signed-in user overwrite or delete the files of single users or teams or read files meant only for them, an insert policy that lets users write into each other's folders and a select policy on a whole public bucket.
  - After: The fault is a policy that lets anyone without an account write, one that lets them read the private files of single users or teams, a policy that lets every signed-in user overwrite or delete the files of single users or teams or read files meant only for them, an insert policy that lets users write into each other's folders and a select policy on a whole public bucket.
- In what the rule says
  - Before: (nothing)
  - After: When such a policy covers SELECT or ALL on a private bucket whose files belong to single users or teams, people without an account can read them, which is high, or critical when the files are sensitive as described under fault two.
- In what the rule says
  - Before: When the code shows whose files they are but not what they hold, it stays high.
  - After: When the code shows whose files they are, it is high in every other case, also when they aren't sensitive or when the code doesn't show what they hold.
- In what the rule says
  - Before: (nothing)
  - After: When the files are sensitive, the severity of fault two holds.

**Where they stand.** The sentence on people without an account ends fault one, after "overwrite or delete it. High." The
sentence "When the files are sensitive, the severity of fault two holds." ends fault four, after "Medium."

**Why, and what each changes for a finding.**

- **A public bucket with sensitive files. Severity up.** Fault four said medium for every bucket, while fault two says
  critical for invoices. Listing them is now critical. Files that aren't sensitive stay medium.
- **Reading without an account. Catches more.** Fault one named only writing. A private bucket that everybody can read was
  in no fault by its own words, although fault two gave a severity for it. It is now high, or critical for sensitive files.
- **Files that aren't sensitive. Severity up.** The text had no severity for them, so the AI could choose medium. It is now
  high, as the reviewer proposed.

The first two sentences are the reviewer's, word for word. For the third the reviewer named only the severity, so its words
are mine. It covers files that aren't sensitive and files the code says nothing about.

**One fault, one rule.** That a bucket with private files is public at all belongs to SUPABASE-STORAGE-PUBLIC-BUCKET-1. This
rule reports the policy that lists them. An app can have both, at two places.

**Checked.**

- A policy that covers a whole bucket "lets every client list every file in it, in a public bucket too", and downloads from
  a public bucket are "served to anyone, without checking policies":
  [Storage access control](https://supabase.com/docs/guides/storage/security/access-control).
- Listing and downloading from a private bucket need a SELECT policy:
  [Storage permissions](https://supabase.com/docs/guides/storage/security/permissions).
- A policy without a TO clause applies to all roles: "The default is PUBLIC":
  [CREATE POLICY](https://www.postgresql.org/docs/current/sql-createpolicy.html). I also ran it on PostgreSQL 16. With no
  policy the role `anon` saw 0 of 2 rows. With a policy for SELECT or ALL without TO it saw both. With `to authenticated`
  it saw none.
- **Not confirmed by a test:** I had no live Supabase project, so the behavior of Storage itself comes from the pages.

**Cases.** Two apps, five cases:

| Case | Severity | What it shows |
| --- | --- | --- |
| `passports-in-a-private-bucket` | critical | People without an account read identity cards |
| `scores-without-an-account` | high | People without an account read files that aren't sensitive |
| `photos-of-hired-violins` | high | Every signed-in user reads files of others that aren't sensitive |
| `invoices-in-a-public-bucket` | critical | Everybody lists invoices in a public bucket |
| `portraits-listed-by-anyone` | medium | Everybody lists portraits in a public bucket, as before |

## Point 3: taking over an account

**Severity up.** No rule text changes. The engine holds a finding on a redirect at medium, or at high with a credential,
unless its words name something worse. "Account takeover" counted, the verb didn't.

| Words beside the redirect | Rated | Ended at | Ends at now |
| --- | --- | --- | --- |
| "Anybody can set a new password for any member" | critical | high | critical |
| "A stranger takes over the account of any user" | critical | medium | critical |

- **Commit 3dd5d2f50** adds the forms of "take over the account", "take over an account", "take over another user's account" and
  "set a new password" to the list of worse effects. It only keeps the rating that the AI gave. It never raises one.
- **Commit da6fa8201** lets such words raise a rating, which is the second half of your point. "Take over any account",
  "impersonate any user" and "assume any user's identity" already made a finding critical. Now their other forms do too:
  takes, taking and the like. One account isn't enough for that: "takes over the account that is signed in on it" stays as
  rated.
- A redirect that only stands behind a page for passwords stays medium. That is tested.
- "Assuming any user's identity" ends at high, because "assuming" also opens a condition and a condition stops at high.

**Tests.** `severity_ceiling_open_redirect_takes_nothing_from_a_taken_over_account` and
`severity_floor_reads_a_full_compromise_in_every_form_of_its_verb`. A case for `prove-rule` can't show this: such a finding
has an id that the AI made up, and a case tests one rule of the library.

## Point 4: rules of the customer's own

**Severity up or down, as the customer wrote.** No rule text changes. A rule of the library is free of the limit on
redirects, because its text rates the fault. A rule that the customer wrote has a text too and was still held.

| The customer's text | Rated | Ended at | Ends at now |
| --- | --- | --- | --- |
| "A target from the request is high." | high | medium | high |
| The same | critical | medium | high |
| "... critical on the payment page, and low in the help pages." | low | medium | low |
| Names no severity | critical | medium | medium, as before |

**Commit 41e620128.** The reviewer wanted to exempt every rule of the customer's own. I chose the narrower way, because a limit
may change only where the rule's own text names that severity.

**One limit of it.** The start page of the app hands an inspection only rules of the library today. A rule of the customer's
own arrives when the request for the inspection holds it. The change works there and has no effect elsewhere.

**Tests.** `severity_ceiling_open_redirect_follows_the_customers_own_rule` and, through the whole severity check with a
stand-in for the AI, `the_severity_check_keeps_what_the_customers_own_rule_says_about_a_redirect`.

## Point 5: a public channel that shows who is online

### SUPABASE-REALTIME-AUTHORIZATION-1

version 7 to 8. **Severity up** in the cases it names. The gap for the topic is wording only.

- In what the rule says
  - Before: It's high for messages, documents and personal notifications and medium when the channel shares only who is online or typing.
  - After: It's high for messages, documents and personal notifications. When the channel shares only who is online or typing, it's medium, also with a name, a picture or a user id, and high when an email address, a phone number or a place goes along or when being there tells something private, such as who is a patient of a practice.
- In the advice
  - Before: First add policies on `realtime.messages` for `<topic>`: one for `select`, so that its members can receive, and one for `insert` where clients send.
  - After: First add policies on `realtime.messages` for the channel's topic: one for `select`, so that its members can receive, and one for `insert` where clients send.

**My answer to your question: medium stays, with two exceptions that are high.** Medium was already in the text. It didn't
say what holds when more than a dot beside a name is sent.

- **Medium** when only who is online or typing is shared, also with a name, a picture or a user id. A stranger learns who
  works when, and can send false entries.
- **High** with an email address, a phone number or a place, because strangers can collect them.
- **High** when being there is private in itself, such as the waiting room of a practice.
- **Not low.** Everybody on the internet can listen, and in doubt the rating is too high rather than too low.

**One fault, one rule.** Personal data in Presence that the feature doesn't use belongs to
SUPABASE-REALTIME-PRESENCE-IDENTITY-1, on private channels too. This rule reports the public channel.

**Checked.**

- On a public channel "no policy check runs, but anyone holding your project's anon key can subscribe to and broadcast on any
  public channel": [Realtime settings](https://supabase.com/docs/guides/realtime/settings).
- Policies on `realtime.messages` decide about private channels, Presence included:
  [Realtime authorization](https://supabase.com/docs/guides/realtime/authorization).
- The app chooses what Presence sends, and every subscriber gets it:
  [Presence](https://supabase.com/docs/guides/realtime/presence).
- **Drawn from two pages:** none of them says in one sentence that a stranger reads Presence on a public channel. It follows
  from the first and the third.

**Cases.** `colleagues-at-the-desk`: medium. `patients-in-a-course`: high, because the name of the course names the illness.

## Point 6: the reviewer's sentences marked as later

`severity-reach.md` lists eight. Six are above:

| Nr there | Subject | Where |
| --- | --- | --- |
| 1 | A maximum for SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 | Below |
| 2 | "Without authentication" lifts a redirect | Below |
| 3 | The Supabase client in Python | Point 1 |
| 4, 5, 6 | Storage | Point 2 |
| 7 | Taking over an account | Point 3 |
| 8 | Rules of the customer's own | Point 4 |

### SEC-SIGNIN-RETURN-ADDRESS-EXACT-1

version 5 to 6. **Severity down.** No sentence changes, only a setting.

- Before: no `max_severity`
- After: `max_severity = "high"`

**Why.** The text calls its gravest case high: a pattern in the host that a stranger's page can match. A finding that the AI
rates critical stays critical today, against the text.

**What it changes for a finding.** Critical becomes high. All others stay.

**What speaks against it.** Such a pattern can hand a stranger the proof of a login. The victim has to follow a link first,
and the text has weighed that. If you see it as critical, the sentence should change and not the setting.

**Checked.** Supabase recommends "setting the exact redirect URL path for your site URL in production":
[Redirect URLs](https://supabase.com/docs/guides/auth/redirect-urls).

**Cases.** No new one. The library has one for the open host (high) and one for the open path (low), and both keep their
severity.

### SEC-NO-OPEN-REDIRECT-1: "without authentication"

**Severity down.** The rule says "An open redirect is medium, also after a sign-in." When the finding also says "without
authentication", the engine makes it high. That is your earlier decision on access without a sign-in.

**My answer: the sentence of the rule should hold.** A redirect lets nobody past a sign-in. The words describe the route and
no worse fault. Many redirects are on open routes, so the same fault is medium or high by the choice of words.

**Commit 20b6a4ae1** does this for this one rule and only for a plain redirect. The finding is still lifted when it names a
credential, personal data, a write, a full compromise or an effect such as script. A high rating by the AI stays.

**What speaks against it.** In doubt the rating should be too high. Here the text leaves no doubt, but it is your decision
that is narrowed.

**Fault four of the storage rule stays as it is.** Listing files without an account is access without a sign-in, so the
minimum fits there. The same holds for the public channel of point 5. When a finding on the portraits or on the colleagues
says "without authentication", it ends at high and not at medium. The two medium cases can fail a paid run for that reason.

**Checked.** The harm of an open redirect is mainly phishing: [CWE-601](https://cwe.mitre.org/data/definitions/601.html).

**Test and case.** `severity_floor_leaves_a_plain_redirect_on_an_open_route_to_its_rule`, and the case `link-in-the-letter`:
medium, on a route without a sign-in.

## Point 7: rule texts with gaps

**Wording only, in all 20 rules.** A gap such as `<table>.<column>` is filled in when a check knows the name. In these
rules nobody fills it, and the client reads "the affected resource" in the middle of a command. In a recorded report of the
tests it says "revoke execute on function the affected function(the affected resource)".

- In a sentence the gap becomes plain words.
- In a command it becomes an example with ordinary names, and the text says to use one's own.
- `<path>` and `<file>` stay, because they are always filled.
- `<function-name>` stays in a sentence of the two rules whose check knows the name. In their commands dots take its place.

**What it changes for a finding.** Nothing: no fault, no severity. So there is no case for `prove-rule`.

**The branch `claude/package-eight-fixes`** prints a readable phrase in place of such a gap, for example "the affected
column", and its release check names a gap that is left over. Both changes fit together: with these texts there is less to
fill in.

**Checked.** I ran these on PostgreSQL 16, and each did what the text says: the index over live rows with its upsert, both
checks, the change of the time type, the two function commands, the rights on columns and the view in front of a materialized
view. The other sources:

- [CREATE INDEX](https://www.postgresql.org/docs/current/sql-createindex.html): `\d` shows a failed index as INVALID.
- [ALTER TABLE](https://www.postgresql.org/docs/current/sql-altertable.html): NOT VALID, and SET NOT NULL after a valid check.
- [ALTER FUNCTION](https://www.postgresql.org/docs/current/sql-alterfunction.html) and
  [REVOKE](https://www.postgresql.org/docs/current/sql-revoke.html): the name with the types of the parameters.
- [Broadcast](https://supabase.com/docs/guides/realtime/broadcast): the order in `realtime.send` is payload, event, topic and
  private.
- [Secure use of GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use) and
  [git ls-remote](https://git-scm.com/docs/git-ls-remote): the full commit id and the search by tag. I ran the command on a
  public action and it printed the id.
- [Doctest in pytest](https://docs.pytest.org/en/stable/how-to/doctest.html): both options.

### SQL-DB-INDEX-1

version 10 to 11

- In the advice
  - Before: Add the index on `<table>.<column>` in a new migration, and don't edit one that has been applied.
  - After: Add the index on the column that points to the other table in a new migration, and don't edit one that has been applied.
- In the advice
  - Before: Verify that the index exists and is valid: in psql, `\d <table>` shows INVALID if it isn't.
  - After: Verify that the index exists and is valid: in psql, `\d` with the name of the table shows INVALID if it isn't.

### SQL-ENUM-TEXT-CONSTRAINT-1

version 9 to 10

- In the advice
  - Before: First list the values that `<table>.<column>` holds now, and correct the ones outside the list after a backup.
  - After: First list the values that the column holds now, and correct the ones outside the list after a backup.
- In the advice
  - Before: Then add `CHECK (<column> IN (...)) NOT VALID` and run VALIDATE CONSTRAINT in a separate step, so that a large PostgreSQL table stays usable, or add a foreign key to a lookup table the same way.
  - After: Then add `CHECK (status IN ('open', 'done')) NOT VALID`, with your own column and values, and run VALIDATE CONSTRAINT in a separate step, so that a large PostgreSQL table stays usable, or add a foreign key to a lookup table the same way.

### SQL-INVARIANTS-CONSTRAINTS-1

version 8 to 9

- In the advice
  - Before: First find the rows of `<table>.<column>` that break the rule (empty values, duplicates, numbers out of range), correct them after a backup, and make sure that no running code still writes such values.
  - After: First find the rows that break the rule (empty values, duplicates, numbers out of range), correct them after a backup, and make sure that no running code still writes such values.
- In the advice
  - Before: For a required column do that with `CHECK (<column> IS NOT NULL)`, then run SET NOT NULL and drop the check.
  - After: For a required column do that with `CHECK (email IS NOT NULL)`, with your own column, then run SET NOT NULL and drop the check.

### SQL-PRIVILEGED-WRITE-AUDIT-1

version 10 to 11

- In the advice
  - Before: In the same transaction as `<privileged action>`, insert a row into an audit table (such as `audit_log`) with the acting user, the action, the id of the affected row, the changed fields before and after and the time.
  - After: In the same transaction as the privileged action, insert a row into an audit table (such as `audit_log`) with the acting user, the action, the id of the affected row, the changed fields before and after and the time.

### SQL-SOFT-DELETE-PARTIAL-INDEX-1

version 6 to 7

- In the advice
  - Before: If a deleted row's value may be used again: first create the new index, `CREATE UNIQUE INDEX CONCURRENTLY ... ON <table> (<column>) WHERE deleted_at IS NULL`, outside a transaction. Then change every upsert to `ON CONFLICT (<column>) WHERE deleted_at IS NULL`.
  - After: If a deleted row's value may be used again: first create the new index, `CREATE UNIQUE INDEX CONCURRENTLY users_live_email ON users (email) WHERE deleted_at IS NULL` with your own names, outside a transaction. Then change every upsert to `ON CONFLICT (email) WHERE deleted_at IS NULL`, again with your own column.

### SQL-TIMESTAMPTZ-1

version 10 to 11

- In the advice
  - Before: First find out in which time zone the values of `<table>.<column>` were written, and take a backup. On a small table change the type with `ALTER TABLE ... ALTER COLUMN ... TYPE timestamptz USING <column> AT TIME ZONE '<known-write-zone>'`.
  - After: First find out in which time zone the values of the column were written, and take a backup. On a small table change the type with `ALTER TABLE orders ALTER COLUMN paid_at TYPE timestamptz USING paid_at AT TIME ZONE 'America/New_York'`, with your own names and the zone the values were written in.

### SUPABASE-AUTH-MFA-PRIVILEGED-1

version 9 to 10

- In the advice
  - Before: Decide first for whom `<action>` needs the second factor: for all admins, or for everyone who has set one up.
  - After: Decide first for whom the action needs the second factor: for all admins, or for everyone who has set one up.

### SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1

version 13 to 14

- In the advice
  - Before: First find out who calls `<function-name>`: pages, server code, policies, triggers or scheduled jobs. If only server code calls it, run `grant execute on function <function-name>(<argument-types>) to service_role;` and then `revoke execute on function <function-name>(<argument-types>) from public, anon, authenticated;`.
  - After: First find out who calls the function: pages, server code, policies, triggers or scheduled jobs. If only server code calls it, run `grant execute on function public.read_order(uuid) to service_role;` and then `revoke execute on function public.read_order(uuid) from public, anon, authenticated;`, with the name of your function and the types of its parameters.

### SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1

version 16 to 17

- In the advice
  - Before: Then run `revoke execute on function <function-name>(<argument-types>) from public, anon, authenticated;` and drop the function once nothing uses it.
  - After: Then take away the right to run it: `revoke execute on function ... from public, anon, authenticated;`, with its name and the types of its parameters in place of the dots. Drop the function once nothing uses it.

### SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1

version 13 to 14

- In the advice
  - Before: First find out who calls `<function-name>`: pages, server code, triggers or scheduled jobs. If only server code calls it, run `grant execute on function <function-name>(<argument-types>) to service_role;` and then `revoke execute on function <function-name>(<argument-types>) from public, anon, authenticated;`.
  - After: First find out who calls the function: pages, server code, triggers or scheduled jobs. If only server code calls it, run `grant execute on function public.close_order(uuid) to service_role;` and then `revoke execute on function public.close_order(uuid) from public, anon, authenticated;`, with the name of your function and the types of its parameters.

### SUPABASE-FUNC-SEARCH-PATH-1

version 13 to 14

- In the advice
  - Before: For a function that is in use, the smallest change is a new migration with `alter function <function-name>(<argument-types>) set search_path = public, extensions, pg_temp;`.
  - After: For a function that is in use, the smallest change is a new migration that sets the search path of `<function-name>`: `alter function ... set search_path = public, extensions, pg_temp;`, with its name and the types of its parameters in place of the dots.

### SUPABASE-STORAGE-SIGNED-URL-1

version 9 to 10

- In the advice
  - Before: If the URL is saved in `<table>.<column>`, take a backup and add a column for the file's path.
  - After: If the URL is saved in a column, take a backup and add a column for the file's path.
- In the advice
  - Before: Fill the path of the existing rows from their old URLs: it's the part after `/object/sign/<bucket>/` and before the `?`, URL-decoded.
  - After: Fill the path of the existing rows from their old URLs: it's the part after `/object/sign/`, the bucket's name and its slash, up to the `?`, URL-decoded.

### SUPABASE-EXPOSURE-MATVIEW-1

version 12 to 13

- In the advice
  - Before: First decide who may see the rows of `<matview>`.
  - After: First decide who may see the rows of the materialized view.
- In the advice
  - Before: Otherwise find out which pages read it through the API and give them a replacement first: an ordinary view that filters by the caller (`create view public.<name> as select ... from <matview> where user_id = (select auth.uid());`) with `revoke all` on that view from `public`, `anon` and `authenticated` and `grant select` on it to `authenticated`. Don't set `security_invoker` on this view, because its readers no longer have a right on `<matview>`. Move the pages to it and then run `revoke all on <matview> from public, anon, authenticated;` in a new migration.
  - After: Otherwise find out which pages read it through the API and give them a replacement first: an ordinary view that filters by the caller (`create view public.my_totals as select ... from public.totals where user_id = (select auth.uid());`, with your own names) with `revoke all` on that view from `public`, `anon` and `authenticated` and `grant select` on it to `authenticated`. Don't set `security_invoker` on this view, because its readers no longer have a right on the materialized view. Move the pages to it and then run `revoke all on public.totals from public, anon, authenticated;`, again with your own name, in a new migration.
- In the advice
  - Before: Where pages still read `<matview>` itself, the role that should read it can, and the role you revoked is refused. Where they read the new view, a visitor and a signed-in user are refused on `<matview>`, and two users each see only their own rows in the new view.
  - After: Where pages still read the materialized view itself, the role that should read it can, and the role you revoked is refused. Where they read the new view, a visitor and a signed-in user are refused on the materialized view, and two users each see only their own rows in the new view.

### SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1

version 7 to 8

- In the advice
  - Before: In a trigger use `realtime.send(jsonb_build_object(...), <event>, <topic>, true)` in place of `realtime.broadcast_changes(...)`.
  - After: In a trigger use `realtime.send(jsonb_build_object(...), 'changed', 'order:' || new.id, true)`, with your own event and topic, in place of `realtime.broadcast_changes(...)`.
- In the advice
  - Before: For `postgres_changes` on `<table>` the same people can also read `<column>` with a normal query, so a `select` on the subscription doesn't close the gap. Move `<column>` into a table of its own.
  - After: For `postgres_changes` the same people can also read the column with a normal query, so a `select` on the subscription doesn't close the gap. Move the column into a table of its own.
- In the advice
  - Before: Taking the right to the column away (`revoke select` on the table, then `grant select (<columns>)`) fits only when nobody signed in as that role needs it, because the owner loses it too. That grant has to hold the primary key, or Realtime stops sending the rows, and every `select('*')` on `<table>` fails until it names its columns. Verify on a test project as a second user that neither a received message nor a query returns `<column>` for someone else's row.
  - After: Taking the right to the column away (`revoke select` on the table, then `grant select (id, status)` with the columns that may be read) fits only when nobody signed in as that role needs it, because the owner loses it too. That grant has to hold the primary key, or Realtime stops sending the rows, and every `select('*')` on the table fails until it names its columns. Verify on a test project as a second user that neither a received message nor a query returns the value for someone else's row.

### ARCH-APP-DATABASE-AGREE-1

version 7 to 8

- In the advice
  - Before: For a required column do the same with `CHECK (<column> IS NOT NULL)` and then run SET NOT NULL.
  - After: For a required column do the same with `CHECK (email IS NOT NULL)`, with your own column. Then run SET NOT NULL.

### ARCH-SERVER-AUTHZ-1

version 15 to 16

- In the advice
  - Before: Taking away the right to the column is the last choice, and then for both ways: `revoke insert, update` on the table, then `grant insert (<columns>), update (<columns>)`.
  - After: Taking away the right to the column is the last choice, and then for both ways: `revoke insert, update` on the table, then `grant insert (name, note), update (name, note)` with the columns that users may write.

### CICD-PIN-THIRD-PARTY-ACTIONS-1

version 9 to 10

- In the advice
  - Before: Take the id from the action's own repository and not from a fork, and compare it with the publisher's release page. `git ls-remote https://github.com/<owner>/<repo> 'refs/tags/<tag>*'` shows it.
  - After: Take the id from the action's own repository and not from a fork, and compare it with the publisher's release page. `git ls-remote https://github.com/acme/deploy-action 'refs/tags/v4.2.1*'` shows it, with the address and the tag of your action.

### PROC-STORY-DOCS-1

version 3 to 4

- In the advice
  - Before: Configure the pipeline so completing a story emits two files keyed by the story id: a developer-facing doc at docs/\<story-id>/technical/\<story-id>-dev.md covering design rationale and implementation decisions, and a user-facing doc at docs/\<story-id>/user/\<story-id>-guide.md covering what changed and how to use it.
  - After: Configure the pipeline so completing a story emits two files into a folder under docs/ that is named after the story id: a developer-facing doc in its folder technical/, named after the story id and ending in -dev.md, covering design rationale and implementation decisions, and a user-facing doc in its folder user/, named after the story id and ending in -guide.md, covering what changed and how to use it.

### TESTING-DOC-EXAMPLES-RUN-1

version 2 to 3

- In the advice
  - Before: In Python `pytest --doctest-modules src/<package>` runs the ones in docstrings. Give it the folder of the package and not the whole repository, because it imports every file and so runs scripts that do their work when they are loaded. `--doctest-glob='*.md'` runs lines with `>>>` in Markdown, where an empty line has to stand before the closing fence, or the fence counts as output.
  - After: In Python `pytest --doctest-modules src/orders` runs the ones in the docstrings of a package named orders. Give it the folder of your package and not the whole repository, because it imports every file and so runs scripts that do their work when they are loaded. `--doctest-glob='*.md'` runs lines with `>>>` in Markdown, where an empty line has to stand before the closing fence, or the fence counts as output.

## What I would not do

- **Fill the gap in SEC-NO-END-OF-LIFE-RUNTIME-1 and SEC-NO-KNOWN-VULNERABLE-RUNTIME-1.** Only the automatic check reports
  under them, and it always puts the name and version in. Without the gap the client would lose them. If you want it anyway,
  the words are "Move the runtime that `<path>` names to a release line ..." in the first and "Upgrade the runtime that
  `<path>` names to the latest patch release of its line, ..." in the second.
- **Low for a channel that shows only who is online.** Everybody can listen, and in doubt the rating is too high.
- **Free the storage rule or the channel rule from the minimum for access without a sign-in.** Reading without an account is
  just what it is for.
- **Free every rule of the customer's own from the limit on redirects.** One that names no severity would lose the only
  measure there is.
- **Add "account takeover" to the list of worse effects.** It already makes a finding critical.
- **Change the limit on CORS for rules of the customer's own.** It has the same gap as the limit on redirects. It isn't in
  the collected points, so I only note it.
- **Follow the other proposals of `severity-reach.md` now,** such as those for the Firebase checks. They are proposals of that
  page and not sentences of the reviewer marked as later.
- **Change the case `door-opening-written-down`.** The reviewer called it optional, and the code already looks at the declared
  length first.

## After your yes

**The engine.** The four changes are on this branch already. To take one out, apply its patch. They work in any order and
together, and with all four the code of the engine is as it was before:

| Commit | Patch in `round-3/leave-out/` |
| --- | --- |
| 3dd5d2f50 | `point-3-account.patch` |
| da6fa8201 | `point-3-any-account.patch` |
| 41e620128 | `point-4-own-rules.patch` |
| 20b6a4ae1 | `point-6-open-route.patch` |

```bash
git apply docs/design/next-rules/round-3/leave-out/point-6-open-route.patch
```

**The rule texts and the cases.** Delete the patches and the cases you don't want, then run this from the root of the repository:

```bash
git apply docs/design/next-rules/round-3/library/*.patch
```

The library holds one case of SQL-DB-NPLUSONE-1 without a folder of its own. It needs one before a second case fits:

```bash
cd crates/cli/tests/fixtures/prove-rule/cases/SQL-DB-NPLUSONE-1 && mkdir tenant-of-each-plot && git mv fault right key.toml tenant-of-each-plot/ && cd -
```

```bash
cp -r docs/design/next-rules/round-3/cases/* crates/cli/tests/fixtures/prove-rule/cases/
```

```bash
cargo run -p camerata -- corpus lock
```

```bash
UPDATE_RULE_SETTINGS=1 cargo test -p camerata-rules --test rule_settings
```

```bash
CAMERATA_WRITE_COUNT_SURFACES=1 cargo test -p camerata-server --lib count_surfaces_drift
```

The last one writes a recorded snapshot of the reports again. No count in it moves. 18 texts do, 9 in `inspection.json` and
the same 9 in the workbook. They are the new advice of SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1,
SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 and SUPABASE-FUNC-SEARCH-PATH-1, three times each. No other recorded output changes.

Three tests of the library quote a sentence with a gap. Their new words are in the patches of
SUPABASE-EXPOSURE-MATVIEW-1, SUPABASE-REALTIME-AUTHORIZATION-1 and SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1.

## What was run

On this branch, with the library as it is:

| Check | Result |
| --- | --- |
| Tests of `camerata-rules` | 608 of 608 pass |
| Tests of `camerata-server`, without the two `30k_site` tests | 11,439 of 11,439 pass |
| Free check of the cases of `prove-rule` in the library | 18 of 18 pass |
| `cargo clippy --workspace --all-targets` with `RUSTFLAGS="-D warnings"` | No warning |
| `scripts/ci-script-tests.sh` | 32 of 32 pass |

After these runs only the tests of the four engine changes moved to other places in their file. The tests on severity and the
search for warnings ran again after that and pass. Each of the four patches in `leave-out` was also tried alone: the code
builds without a warning.

With all 24 patches and ten cases in place, in a copy that isn't on the branch:

- The lock took 24 new versions, and all 608 tests of `camerata-rules` pass.
- The tests of `camerata-server` pass, with the recorded snapshot written again. After the last changes of wording I ran the
  integration tests again and, of the unit tests, those on severity, advice, reports and recorded outputs.
- The free check of the cases passes for all of them, the ten new ones included.

The checks ran on Linux and not on a Mac:

- Three tests of the server start `cargo`, which only the administrator can do on that machine. They passed there on their own.
- The test of the disk guard needs the `df` of a Mac. It ran with a small stand-in for it.

**Not run:** `camerata prove-rule` itself, because it costs money, and the patches one by one. They touch different places and
each applies alone.
