# Round 4: what two outside reviewers said about the round 3 texts

December 29, 2026. Two outside reviewers read the final wording of [round 3](round-3-proposals.md). Below stands what was taken, what
was left and why. I sorted by evidence and not by votes. Nothing here is in the library. You decide on each sentence at the end.

**Both reviewers keep** the sentence of SQL-DB-NPLUSONE-1 and the maximum of high for SEC-SIGNIN-RETURN-ADDRESS-EXACT-1. Nothing
changes there.

## Every point in one line

| Nr | Subject | Taken? | Why | Source or proof |
| --- | --- | --- | --- | --- |
| 1 | The Supabase client in Python | In part | It waits as long as `psycopg2` does, so an ordinary query stays medium. "A whole table" was a poor example | [Measured](#1-the-supabase-client-in-python), [libpq](https://www.postgresql.org/docs/current/libpq-connect.html), [client](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/_sync/request_builder.py) |
| 2 | Files in Supabase Storage | Yes, with one sentence added | "Such a policy" pointed at writing, and a policy for downloads was excused for everybody | [Permissions](https://supabase.com/docs/guides/storage/security/permissions), [helper functions](https://supabase.com/docs/guides/storage/schema/helper-functions) |
| 3 | Who is online | Yes, without the topic | "Tells something private" fits every channel for members | [Settings](https://supabase.com/docs/guides/realtime/settings), [Presence](https://supabase.com/docs/guides/realtime/presence) |
| 4 | A redirect that takes over an account | Yes, both proposals | At least high when it does so itself, medium when it only helps phishing | Test, failed before |
| 5 | "Takes over any account" makes critical | In part | Denied sentences raise nothing now, and neither does phishing behind a redirect. A chain of faults still counts. The maximum of a rule holds already | Test, failed before |
| 6 | A customer's own severity | Yes, both proposals | "Medium" lowered a leaked sign-in ticket | Test, failed before |
| 7 | "Without authentication" | Left | A missing header beside a plain redirect keeps nothing high. The reviewer's fear isn't so | Test, passed before too |
| 8 | CICD-PIN-THIRD-PARTY-ACTIONS-1 | Yes | The second line ran as a command of its own | Ran in a shell |
| 9 | SQL-SOFT-DELETE-PARTIAL-INDEX-1 | Yes | The upsert changed the deleted row | Ran on PostgreSQL 16, [INSERT](https://www.postgresql.org/docs/current/sql-insert.html) |
| 10 | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | Yes | The message for a deleted row was lost | Ran on PostgreSQL 16, [triggers](https://www.postgresql.org/docs/current/plpgsql-trigger.html) |
| 11 | SQL-TIMESTAMPTZ-1 | Yes | The example moved a time by four hours without an error | Ran on PostgreSQL 16 |
| 12 | SUPABASE-FUNC-SEARCH-PATH-1 | Yes | The gap was still there | Read |

## Less strict than today

"Today" means the library and the program as they were before round 3. Only these rate less or catch less than today:

| Where | What is less strict |
| --- | --- |
| Point 1 | A quick query through the Supabase client is medium. The AI could say high until now |
| Point 4 | An open redirect with "account takeover" by phishing ends at medium. The word alone made it critical |
| Point 5 | A sentence that denies a full compromise raises nothing. "Without taking over any account" isn't new to the program: "take over any account" and four more made a finding critical in every sentence |
| Point 6 | A leaked token, script or a taken over account can end at medium or low when the customer's own rule rates just that harm so |

Two more changes are milder than the third version of round 3 and still stricter than today:

- **Point 2:** a policy that shows only the names of private files is medium. The third version would have said high, and the library
  says nothing.
- **Point 3:** that only members should get in no longer makes a channel high by itself. In the library it is medium.

## The sentences

"Before" is the library today, or (nothing) for a new sentence. "Round 3" is what the reviewers read.

### 1. The Supabase client in Python

PYTHON-NO-BLOCKING-IO-ASYNC-1. **Less strict** than today.

- Before: (nothing)
- Round 3: A call through the Supabase client to the app's own database counts as an ordinary database query, unless the code shows that it can take two seconds or more, such as a report over a whole table.
- Now: A call through the Supabase client to the app's own database counts as an ordinary database query, unless the code shows that it can take two seconds or more, such as a report over millions of rows.

**The facts.** I ran both clients on December 29, 2026: supabase 2.34.3 and psycopg2 2.9.13.

| Question | Supabase client | `psycopg2` |
| --- | --- | --- |
| Time limit by default | 120 seconds | None. "Not specified means wait indefinitely" for the connection |
| A server that never answers | Still waiting after 15 seconds | Still waiting after 15 seconds |
| A server that says it is busy (503) | Tries a read four times and waits 7 seconds in between | Doesn't apply |
| Limit in the database | 3 seconds for visitors, 8 for signed-in users ([time limits](https://supabase.com/docs/guides/database/postgres/timeouts)) | None in PostgreSQL itself, 2 minutes for `postgres` on Supabase |

- **What was left:** high for every call to a hosted Supabase database. A hosted database is as far away for `psycopg2`, and that driver
  waits longer. The same query would be medium with one and high with the other.
- **Another reason:** the address of the database comes from a setting. So the code hardly ever shows whether it is hosted or local.
- **What was taken:** a whole table can hold ten rows, so it says nothing about the wait. Millions of rows do.
- **What speaks against it:** when the database hangs, the whole server hangs for up to two minutes. If you want high for that, it
  should be high for every database client, and that is a change of its own.

**Tests.** `donation-kept-in-supabase` is medium. `season-of-the-rowing-club` is high, with 41 million rows.

### 2. Files in Supabase Storage

SUPABASE-STORAGE-OBJECT-POLICY-1. **Catches more** than today.

At the end of fault one:

- Before: (nothing)
- Round 3: When such a policy covers SELECT or ALL on a private bucket whose files aren't meant for everyone, people without an account can read them, which is high, or critical when the files are sensitive as described under fault two.
- Now: It is the same fault when a policy for them covers SELECT or ALL and lets them download files from a private bucket that aren't meant for everyone, also when they can't write there. That is high, or critical when the code shows that the files are sensitive as described under fault two. A policy that only lets them list such files shows the names and not the content, which is medium.

At the end of fault four:

- Before: (nothing)
- Round 3: When the files are sensitive or meant only for single users or teams, the severity of fault two holds.
- Now: When the list leads people to files that they shouldn't see, it is high, or critical when the code shows that the files are sensitive as described under fault two, because anyone can download a file from a public bucket by its path.

Among what is correct:

- Before and round 3: a bucket whose files all signed-in users share or may see, with policies to match, such as profile pictures that every signed-in user can read; a SELECT policy limited to downloads with `storage.allow_any_operation` or `storage.allow_only_operation`;
- Now: a bucket whose files all signed-in users share or may see, when its policies let in nobody else, such as profile pictures that every signed-in user can read; a SELECT policy limited to downloads with `storage.allow_any_operation` or `storage.allow_only_operation`, when everybody it applies to may see the files;

**Why.**

- "Such a policy" stands behind a sentence on INSERT, UPDATE, DELETE and ALL. A policy that covers only SELECT isn't one of these.
- A policy for `anon` that allows only downloads was correct by the text, also for invoices. That was a hole.
- Listing and downloading are two operations with names of their own, so a policy can allow one alone.
- **What I added:** the reviewer wrote that the list alone is no download, and gave no severity. The names are still a leak, so it is
  medium and not dropped. In a finding that says "without authentication" the program makes it high, as for every access without a
  sign-in.
- **What I kept:** "Medium." for the list of a public bucket holds also when the code doesn't say whom the files are for. The proposed
  words would have named a severity only for files that are meant for everyone.

**Tests.** Ten cases, three of them new. I ran the policies of the new ones on PostgreSQL 16:

| Case | Severity | A visitor without an account in the faulty version |
| --- | --- | --- |
| `sheets-by-download-without-an-account` | high | Can download and can't list |
| `names-of-the-paid-sheets` | medium | Can list and can't download |
| `sheets-in-a-public-bucket` | high | Can list files that all signed-in users share, and download them |
| `portraits-listed-by-anyone` | medium | The other side: files that are meant for everyone |

### 3. Who is online

SUPABASE-REALTIME-AUTHORIZATION-1. **Severity up** compared with today.

- Before: It's high for messages, documents and personal notifications and medium when the channel shares only who is online or typing.
- Round 3: It's high for messages, documents and personal notifications. When the channel shares only who is online or typing, it's medium, also with a name, a picture or a user id, and high when an email address, a phone number or a person's location goes along or when being there tells something private, such as who is a patient of a practice.
- Now: It's high for messages, documents and personal notifications. When the channel shares only who is online or typing, it's medium, also with a name, a picture or a user id. It's high when what is sent or the presence key holds an email address, a phone number or a person's location, or when the code shows that taking part gives away something sensitive by itself, such as being a patient of a practice. That only members should get in doesn't make it high.

**Why.** Being in the channel of a team tells that somebody belongs to the team, which can be called private. So nearly every channel
for members was high. The presence key is new, because an app chooses it freely and every subscriber gets it.

**What was left:** an address in the topic. Nobody is sent the topic. Whoever joins has to know it already.

**Tests.** `colleagues-at-the-desk` is medium. New is `colleagues-by-their-address`: the same channel with the email address as the key is
high. `patients-in-a-course` is high because the course names the illness.

### 8. CICD-PIN-THIRD-PARTY-ACTIONS-1

Wording only. It stands in the rule twice, and both are changed.

- Before: `git ls-remote https://github.com/<owner>/<repo> 'refs/tags/<tag>*'` shows it.
- Round 3: `git ls-remote https://github.com/acme/deploy-action 'refs/tags/v4.2.1' 'refs/tags/v4.2.1^{}'` shows it, with the address and the tag of your action.
- Now: This command shows it when you replace the address and the tag in both places: `git ls-remote https://github.com/acme/deploy-action 'refs/tags/v4.2.1' 'refs/tags/v4.2.1^{}'`.

The command now stands on one line in the file. Over two lines the shell said "No such file or directory" for the second one.

### 9. SQL-SOFT-DELETE-PARTIAL-INDEX-1

Wording only, in both places.

- Before: Then change every upsert to `ON CONFLICT (<column>) WHERE deleted_at IS NULL`.
- Round 3: Then change every upsert to `ON CONFLICT (email) WHERE deleted_at IS NULL`, again with your own column.
- Now: Then change every upsert to `ON CONFLICT (email) WHERE deleted_at IS NULL`, again with your own column. As long as the old index or constraint exists, PostgreSQL uses it as well, and `DO UPDATE` then changes the deleted row. So add `WHERE users.deleted_at IS NULL` after the assignments, or to the condition that stands there, with your own table name or its alias. Treat an upsert that changes no row as a value that is still in use.

**Ran on PostgreSQL 16,** with one deleted row and both indexes:

| Upsert | What happened |
| --- | --- |
| As round 3 had it | The deleted row got the new name and stayed deleted |
| With the condition | No row changed |
| With the condition, after the old constraint was gone | A new row, and the next upsert changed that one |

I left out "keep reuse disabled": the old index refuses a second row by itself, and the text already says to drop it last.

### 10. SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1

Wording only, in both places.

- Before: In a trigger use `realtime.send(jsonb_build_object(...), <event>, <topic>, true)` in place of `realtime.broadcast_changes(...)`.
- Round 3: In a trigger use `realtime.send(jsonb_build_object(...), 'changed', 'order:' || new.id, true)`, with your own event and topic, in place of `realtime.broadcast_changes(...)`.
- Now: In a trigger use `realtime.send(jsonb_build_object(...), 'changed', 'order:' || coalesce(new.id, old.id), true)`, with your own event and topic, in place of `realtime.broadcast_changes(...)`. When a row is deleted, `new` is empty, so take the fields of the payload from `old` there.

`coalesce(NEW.id, OLD.id)` is also what [the documentation](https://supabase.com/docs/guides/realtime/broadcast) uses for its topic. On
PostgreSQL 16, with a stand-in for `realtime.send`, the message for a deleted row got lost before and arrives now.

### 11. SQL-TIMESTAMPTZ-1

Wording only, in both places.

- Before: On a small table change the type with `ALTER TABLE ... ALTER COLUMN ... TYPE timestamptz USING <column> AT TIME ZONE '<known-write-zone>'`.
- Round 3: On a small table change the type with `ALTER TABLE orders ALTER COLUMN paid_at TYPE timestamptz USING paid_at AT TIME ZONE 'America/New_York'`, with your own names and the zone the values were written in.
- Now: On a small table change the type with `ALTER TABLE orders ALTER COLUMN paid_at TYPE timestamptz USING paid_at AT TIME ZONE '...'`, with your own names. In place of the dots put the zone in which the values were written, such as `Europe/Berlin`. As long as the dots stand there, PostgreSQL refuses the command. A wrong zone moves every time by hours without an error.

With `'...'` PostgreSQL 16 says "time zone "..." not recognized" and changes nothing.

### 12. SUPABASE-FUNC-SEARCH-PATH-1

Wording only, in both places.

- Before: For a function that is in use, the smallest change is a new migration with `alter function <function-name>(<argument-types>) set search_path = public, extensions, pg_temp;`.
- Round 3: For a function that is in use, the smallest change is a new migration that sets the search path of `<function-name>`: `alter function ... set search_path = public, extensions, pg_temp;`, with its name and the types of its parameters in place of the dots.
- Now: For a function that is in use, the smallest change is a new migration that sets the search path of the function: `alter function ... set search_path = public, extensions, pg_temp;`, with its name and the types of its parameters in place of the dots.

The finding itself names the function. SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 has the same gap at the start of its advice. Nobody asked
for it, so I left it. The words would be "If the function runs a statement that its caller sends".

### The other 23 patches

I looked at every command in them for one that runs unchanged and does harm on a common table name. **There is no second one like
number 11.**

| Command | Why it does no such harm |
| --- | --- |
| `CREATE UNIQUE INDEX CONCURRENTLY users_live_email ON users (email) ...` | Runs unchanged on a table `users`. It changes no row, and it fails when two live rows have the same address |
| `revoke` and `grant` on `public.read_order(uuid)`, `public.close_order(uuid)` and `public.totals` | Names that an app hardly has. Without them there is an error and nothing changes. Where one exists, the command does what the rule advises for it |
| `create view public.my_totals as select ...` | The dots don't run |
| `revoke execute on function ...`, `alter function ...` | The same |
| `CHECK (...)`, `ON CONFLICT ...`, `grant select (id, status)`, `grant insert (name, note), update (name, note)`, `using (...)`, `with check (...)` | Only a part of a command |
| `git ls-remote ...`, `pytest --doctest-modules src/orders`, `\d` | They only read or run the tests |

## The program that sets the severity

No rule text changes here. The words are read in a file of their own, `crates/server/src/ai_audit/asserted_words.rs`.

### 4. A redirect that takes over an account (commit b47385fdc)

**Severity up,** and **less strict** for phishing.

| Words beside the redirect | Rated | Today | Round 3 | Now |
| --- | --- | --- | --- | --- |
| "A stranger takes over the account of any user." | medium | medium | medium | high |
| The same | critical | medium | critical | critical |
| "Attackers can use it for phishing to take over an account." | critical | medium | critical | medium |
| "A visitor can be phished, which leads to account takeover." | medium | critical | critical | medium |
| "A phishing link sends the reset token to a stranger, who takes over the account." | medium | medium | medium | high |
| "It appends the sign-in code." | high | medium | medium | high |

- Phishing counts as the way only when it stands in the same sentence and the finding names no secret, no script and no other
  such effect.
- "Sets a new password" keeps a higher rating and doesn't raise one, because many redirects stand behind such a page.
- This holds for findings without a rule of the library behind them. Where SEC-NO-OPEN-REDIRECT-1 stands behind one, its text already
  says high for a sign-in code, a token or another secret.

### 5. "Takes over any account" (commit b47385fdc)

**Less strict** where the sentence denies it.

- **Taken:** "PKCE prevents the recipient from taking over any account" and "without taking over any account" raise nothing now. The AI's
  own rating stays, so nothing is lowered.
- **In doubt the words count:** "nothing prevents", "should prevent", "only the browser prevents", "unless the verifier leaks" and "no
  account takeover protection" all still make it critical.
- **Phishing, in part:** it counts as harmless only behind a redirect. In another fault a phishing mail is often just how the link
  reaches the victim: "The victim opens a phishing mail and the reset route takes over any account."
- **Chained claims, left:** "chained with the open reset route" is a way that exists in the code. The words can't show whether the other
  half exists, so in doubt it stays critical.
- **The maximum of a rule:** the program respects it already. The minimum by wording can write critical first. The rule's own
  `max_severity` comes after it, before anybody sees the row. A finding of SEC-NO-OPEN-REDIRECT-1 ends at high. I added a test for it, and
  it passed before my change too.

### 6. A customer's own severity (commit e9a46da64)

**Less strict** where the customer wrote it so, and stricter elsewhere.

| The customer's text | The finding | Rated | Round 3 | Now |
| --- | --- | --- | --- | --- |
| "A redirect is medium." | The login ticket stands in the address | high | medium | high |
| "A redirect is medium." | It leaks the session token, runs script or takes over the account | high | high | high |
| "A redirect that leaks a token is medium." | It leaks the session token | high | high | medium |
| The same | It leaks the token and runs script | high | high | high |
| "A redirect is medium unless it leaks a token." | It leaks the session token | high | high | high |

- "Info" isn't among the four severities that the program reads from a rule, so it has no effect.
- A customer's text rates a harm only when one part of a sentence names both, such as "a redirect that leaks a token is medium". In
  other wordings the finding stays high, the safe side.

### 7. "Without authentication" (commit bb9a376c0)

**Nothing changes.** The reviewer's example isn't what happens under SEC-NO-OPEN-REDIRECT-1, the rule that the sentence is about: a missing
header, a missing rate limit or a missing log entry beside a plain redirect leaves it at medium. The new test shows five such rows. These
words still lift it, on purpose:

- **Personal data, a write or a deletion** on the same open route. That is access without a sign-in, which is high by your earlier
  decision. Sometimes this finding is the only one that names it.
- **A cookie.** A finding that says "the cookie lacks the Secure flag" beside a redirect is lifted too. The program can't tell it from a
  leaked cookie, so it stays on the high side.

A finding on a redirect with no rule of the library behind it isn't part of this. "Without authentication" makes it critical, today, in
round 3 and now.

## What was run

All of it ran on December 29, 2026. No paid model call was made, so `camerata prove-rule` itself is still to run.

| Check | Result |
| --- | --- |
| The seven new or changed tests of the program against the program of round 3 | Five fail. The two on the maximum and on a missing header pass, because nothing was wrong there |
| All severity tests with the new program | 356 of 356 pass |
| `camerata-server`, without the two `30k_site` tests | 11,447 of 11,447 pass |
| `camerata-rules` | 608 of 608 pass, and the example in the documentation |
| `cargo clippy --workspace --all-targets` without warnings, and `scripts/ci-script-tests.sh` | Clean, and 32 of 32 pass |
| With all 24 patches and all 17 cases in place, only for the test | The same numbers, and the free check of the cases passes |
| Every change to the program taken out alone, and all together | Builds, its tests pass, and with all out the program is as before round 3 |

Three server tests and the test of the disk guard ran in a special way on this machine.
[Round 3](round-3-proposals.md#what-was-run) says how.

## How to say no to one of them

- **A sentence:** delete its patch in `round-3/library/`, or change the sentence there. Points 8 to 12 are in the patch of their rule.
- **The program:** each point has a patch in `round-3/leave-out/`. [Round 3](round-3-proposals.md#after-your-yes) lists them. Points 4 and
  5 leave with point 3 of round 3, because they build on it.
